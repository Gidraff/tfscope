use crate::graph::{DependencyGraph, SimulationResult};
use crate::parser::{Action, ResourceNode};
use nucleo_matcher::{
    pattern::{CaseMatching, Normalization, Pattern},
    Config, Matcher, Utf32Str,
};
use ratatui::widgets::ListState;
use std::{collections::HashSet, fs, time::Instant};

use color_eyre::{eyre::eyre, Result};

use crate::tui::components::impact_report;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPane {
    Resources,
    Diff,
    BlastRadius,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlastEntry {
    pub address: String,
    pub depth: usize,
}

pub struct App {
    pub graph: DependencyGraph,
    pub source_name: String,
    pub action_counts: ActionCounts,
    pub show_secrets: bool,
    pub diff_scroll: u16,
    pub focused_pane: FocusPane,
    pub upstream_entries: Vec<BlastEntry>,
    pub downstream_entries: Vec<BlastEntry>,
    pub search_query: String,
    pub search_active: bool,
    pub action_filters: [bool; 4],
    pub simulated_taints: HashSet<String>,
    export_status: Option<(String, Instant)>,
    addresses: Vec<String>,
    visible_addresses: Vec<String>,
    matcher: Matcher,
    match_buffer: Vec<char>,
    selected: usize,
    blast_selected: usize,
    pub list_state: ListState,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ActionCounts {
    pub create: usize,
    pub update: usize,
    pub delete: usize,
    pub replace: usize,
    pub no_op: usize,
}

impl App {
    pub fn new(graph: DependencyGraph, source_name: impl Into<String>) -> Self {
        let mut action_counts = ActionCounts::default();
        for resource in graph.resources() {
            match resource.action {
                crate::parser::Action::Create => action_counts.create += 1,
                crate::parser::Action::Update => action_counts.update += 1,
                crate::parser::Action::Delete => action_counts.delete += 1,
                crate::parser::Action::Replace => action_counts.replace += 1,
                crate::parser::Action::NoOp => action_counts.no_op += 1,
                crate::parser::Action::Read => {}
            }
        }
        let addresses = graph
            .resources()
            .map(|resource| resource.address.clone())
            .collect::<Vec<_>>();
        let mut list_state = ListState::default();
        list_state.select((!addresses.is_empty()).then_some(0));
        let mut app = Self {
            graph,
            source_name: source_name.into(),
            action_counts,
            show_secrets: false,
            diff_scroll: 0,
            focused_pane: FocusPane::Resources,
            upstream_entries: Vec::new(),
            downstream_entries: Vec::new(),
            visible_addresses: addresses.clone(),
            addresses,
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            match_buffer: Vec::new(),
            search_query: String::new(),
            search_active: false,
            action_filters: [false; 4],
            simulated_taints: HashSet::new(),
            export_status: None,
            selected: 0,
            blast_selected: 0,
            list_state,
        };
        app.refresh_blast_entries();
        app
    }

    pub fn selected_resource(&self) -> Option<&ResourceNode> {
        self.visible_addresses
            .get(self.selected)
            .and_then(|address| self.graph.resource(address))
    }

    pub fn visible_addresses(&self) -> &[String] {
        &self.visible_addresses
    }

    pub fn resources_title(&self) -> String {
        let action_filter = self
            .action_filter_label()
            .map(|label| format!(" [filter: {label}]"))
            .unwrap_or_default();
        let search = if self.search_query.is_empty() {
            String::new()
        } else {
            format!(" /{}", self.search_query)
        };
        format!(
            " Resources ({}/{}){action_filter}{search} ",
            self.visible_addresses.len(),
            self.addresses.len()
        )
    }

    pub fn begin_search(&mut self) {
        self.search_active = true;
    }

    pub fn finish_search(&mut self) {
        self.search_active = false;
    }

    pub fn append_search_char(&mut self, character: char) {
        self.search_query.push(character);
        self.refresh_visible_addresses();
    }

    pub fn backspace_search(&mut self) {
        self.search_query.pop();
        self.refresh_visible_addresses();
    }

    pub fn cancel_search(&mut self) {
        self.search_query.clear();
        self.search_active = false;
        self.reset_action_filters();
    }

    pub fn toggle_action_filter(&mut self, index: usize) {
        if let Some(filter) = self.action_filters.get_mut(index) {
            *filter = !*filter;
            self.refresh_visible_addresses();
        }
    }

    pub fn reset_action_filters(&mut self) {
        self.action_filters = [false; 4];
        self.refresh_visible_addresses();
    }

    pub fn reset_all_filters(&mut self) {
        self.search_query.clear();
        self.search_active = false;
        self.reset_action_filters();
    }

    pub fn has_action_filters(&self) -> bool {
        self.action_filters.iter().any(|&active| active)
    }

    pub fn export_impact_report(&mut self) -> Result<()> {
        let resource = self
            .selected_resource()
            .ok_or_else(|| eyre!("Cannot export impact report: no resource is selected"))?;
        let simulation = (!self.simulated_taints.is_empty()).then(|| self.simulation_result());
        let report = impact_report(
            resource,
            &self.upstream_entries,
            &self.downstream_entries,
            simulation.as_ref(),
        );
        let path = "tfscope-impact.md";
        fs::write(path, report)?;
        self.export_status = Some((format!("Exported blast radius to {path}"), Instant::now()));
        Ok(())
    }

    fn action_filter_label(&self) -> Option<String> {
        let labels = [
            (self.action_filters[0], Action::Create.symbol()),
            (self.action_filters[1], Action::Update.symbol()),
            (self.action_filters[2], Action::Delete.symbol()),
            (self.action_filters[3], Action::Replace.symbol()),
        ];
        let active = labels
            .into_iter()
            .filter_map(|(active, symbol)| active.then_some(symbol))
            .collect::<Vec<_>>();
        (!active.is_empty()).then(|| active.join(","))
    }

    fn refresh_visible_addresses(&mut self) {
        let previously_selected = self
            .selected_resource()
            .map(|resource| resource.address.clone());
        let pattern = (!self.search_query.is_empty()).then(|| {
            Pattern::parse(
                &self.search_query,
                CaseMatching::Ignore,
                Normalization::Smart,
            )
        });
        let mut matches = Vec::new();

        for address in &self.addresses {
            let Some(resource) = self.graph.resource(address) else {
                continue;
            };
            if !Self::matches_action_filters(&resource.action, &self.action_filters) {
                continue;
            }

            let score = if let Some(pattern) = &pattern {
                let haystack = format!("{} {}", resource.address, resource.resource_type);
                let haystack = Utf32Str::new(&haystack, &mut self.match_buffer);
                let Some(score) = pattern.score(haystack, &mut self.matcher) else {
                    continue;
                };
                score
            } else {
                0
            };
            matches.push((address.clone(), score));
        }

        if pattern.is_some() {
            matches.sort_by(|left, right| right.1.cmp(&left.1));
        }
        self.visible_addresses = matches.into_iter().map(|(address, _)| address).collect();
        self.selected = previously_selected
            .and_then(|address| {
                self.visible_addresses
                    .iter()
                    .position(|candidate| candidate == &address)
            })
            .unwrap_or(0);
        self.sync_selection();
    }

    pub fn select_next(&mut self) {
        if !self.visible_addresses.is_empty() {
            self.selected = (self.selected + 1).min(self.visible_addresses.len() - 1);
            self.sync_selection();
        }
    }

    pub fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
        self.sync_selection();
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
        self.sync_selection();
    }

    pub fn select_last(&mut self) {
        if !self.visible_addresses.is_empty() {
            self.selected = self.visible_addresses.len() - 1;
            self.sync_selection();
        }
    }

    pub fn toggle_secrets(&mut self) {
        self.show_secrets = !self.show_secrets;
    }

    pub fn toggle_simulated_taint(&mut self) {
        let Some(address) = self
            .selected_resource()
            .map(|resource| resource.address.clone())
        else {
            return;
        };
        if !self.simulated_taints.insert(address.clone()) {
            self.simulated_taints.remove(&address);
        }
    }

    pub fn clear_simulated_taints(&mut self) {
        self.simulated_taints.clear();
    }

    pub fn simulation_result(&self) -> SimulationResult {
        self.graph.simulate_taints(&self.simulated_taints)
    }

    pub fn scroll_diff_down(&mut self, amount: u16) {
        self.diff_scroll = self.diff_scroll.saturating_add(amount);
    }

    pub fn scroll_diff_up(&mut self, amount: u16) {
        self.diff_scroll = self.diff_scroll.saturating_sub(amount);
    }

    pub fn focus_next(&mut self) {
        self.focused_pane = match self.focused_pane {
            FocusPane::Resources => FocusPane::Diff,
            FocusPane::Diff => FocusPane::BlastRadius,
            FocusPane::BlastRadius => FocusPane::Resources,
        };
    }

    pub fn focus_previous(&mut self) {
        self.focused_pane = match self.focused_pane {
            FocusPane::Resources => FocusPane::BlastRadius,
            FocusPane::Diff => FocusPane::Resources,
            FocusPane::BlastRadius => FocusPane::Diff,
        };
    }

    pub fn select_blast_next(&mut self) {
        let item_count = self.upstream_entries.len() + self.downstream_entries.len();
        if item_count > 0 {
            self.blast_selected = (self.blast_selected + 1).min(item_count - 1);
        }
    }

    pub fn select_blast_previous(&mut self) {
        self.blast_selected = self.blast_selected.saturating_sub(1);
    }

    pub fn upstream_selection(&self) -> Option<usize> {
        (self.blast_selected < self.upstream_entries.len()).then_some(self.blast_selected)
    }

    pub fn downstream_selection(&self) -> Option<usize> {
        self.blast_selected
            .checked_sub(self.upstream_entries.len())
            .filter(|&index| index < self.downstream_entries.len())
    }

    pub fn jump_to_selected_blast(&mut self) {
        let address = if self.blast_selected < self.upstream_entries.len() {
            Some(self.upstream_entries[self.blast_selected].address.clone())
        } else {
            self.downstream_entries
                .get(self.blast_selected - self.upstream_entries.len())
                .map(|entry| entry.address.clone())
        };
        let Some(address) = address else {
            return;
        };
        if !self
            .visible_addresses
            .iter()
            .any(|candidate| candidate == &address)
        {
            self.reset_all_filters();
        }
        if let Some(selected) = self
            .visible_addresses
            .iter()
            .position(|candidate| candidate == &address)
        {
            self.selected = selected;
            self.focused_pane = FocusPane::Resources;
            self.sync_selection();
        }
    }

    pub fn summary_header(&self) -> String {
        let counts = &self.action_counts;
        let mut summary = format!(
            "tfscope • {} | +{} create  ~{} update  -{} delete  -/+{} replace  ({} no-op)",
            self.source_name,
            counts.create,
            counts.update,
            counts.delete,
            counts.replace,
            counts.no_op
        );
        if !self.simulated_taints.is_empty() {
            summary.push_str(&format!(
                " | SIM: {} affected (D to clear)",
                self.simulation_result().affected_count()
            ));
        }
        summary
    }

    pub fn footer_text(&self) -> String {
        if let Some((status, created_at)) = &self.export_status {
            if created_at.elapsed().as_secs() < 4 {
                return status.clone();
            }
        }
        if self.search_active {
            return format!("Search: /{} • Enter: apply • Esc: clear", self.search_query);
        }
        format!(
            "j/k: nav • Tab/h/l: pane • Enter: jump • J/K: diff • /: filter • 1-4: actions • d: sim taint • D: clear • s: secrets [{}] • e: export • q: quit",
            if self.show_secrets {
                "REVEALED"
            } else {
                "MASKED"
            }
        )
    }

    fn sync_selection(&mut self) {
        self.diff_scroll = 0;
        self.refresh_blast_entries();
        self.list_state
            .select((!self.visible_addresses.is_empty()).then_some(self.selected));
    }

    fn matches_action_filters(action: &Action, filters: &[bool; 4]) -> bool {
        if !filters.iter().any(|&active| active) {
            return true;
        }
        match action {
            Action::Create => filters[0],
            Action::Update => filters[1],
            Action::Delete => filters[2],
            Action::Replace => filters[3],
            Action::NoOp | Action::Read => false,
        }
    }

    fn refresh_blast_entries(&mut self) {
        self.blast_selected = 0;
        let Some(address) = self.visible_addresses.get(self.selected).cloned() else {
            self.upstream_entries.clear();
            self.downstream_entries.clear();
            return;
        };
        self.upstream_entries = self
            .graph
            .upstream_dependencies_with_depth(&address)
            .into_iter()
            .map(|(depth, resource)| BlastEntry {
                address: resource.address.clone(),
                depth,
            })
            .collect();
        self.downstream_entries = self
            .graph
            .blast_radius(&address)
            .into_iter()
            .map(|(depth, resource)| BlastEntry {
                address: resource.address.clone(),
                depth,
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{Action, ResourceNode};
    use serde_json::Value;

    fn resource(address: &str) -> ResourceNode {
        resource_with_action(address, Action::NoOp)
    }

    fn resource_with_action(address: &str, action: Action) -> ResourceNode {
        resource_with_dependencies(address, action, &[])
    }

    fn resource_with_dependencies(
        address: &str,
        action: Action,
        depends_on: &[&str],
    ) -> ResourceNode {
        resource_with_type(address, "test_resource", action, depends_on)
    }

    fn resource_with_type(
        address: &str,
        resource_type: &str,
        action: Action,
        depends_on: &[&str],
    ) -> ResourceNode {
        ResourceNode {
            address: address.to_owned(),
            resource_type: resource_type.to_owned(),
            name: address.to_owned(),
            provider: "test".to_owned(),
            action,
            before: Value::Null,
            after: Value::Null,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: depends_on
                .iter()
                .map(|address| (*address).to_owned())
                .collect(),
        }
    }

    #[test]
    fn selection_moves_and_stays_within_resource_bounds() {
        let graph = DependencyGraph::new(vec![resource("first"), resource("second")]);
        let mut app = App::new(graph, "test.json");

        assert_eq!(app.selected_resource().unwrap().address, "first");
        app.select_previous();
        assert_eq!(app.selected_resource().unwrap().address, "first");
        app.select_next();
        app.select_next();
        assert_eq!(app.selected_resource().unwrap().address, "second");
        app.select_last();
        app.select_first();
        assert_eq!(app.selected_resource().unwrap().address, "first");
    }

    #[test]
    fn empty_graph_has_no_selected_resource() {
        let mut app = App::new(DependencyGraph::default(), "empty");
        app.select_next();
        app.select_previous();
        app.select_last();
        assert!(app.selected_resource().is_none());
    }

    #[test]
    fn diff_scroll_saturates_and_resets_when_selection_changes() {
        let graph = DependencyGraph::new(vec![resource("first"), resource("second")]);
        let mut app = App::new(graph, "test.json");

        app.scroll_diff_up(1);
        assert_eq!(app.diff_scroll, 0);
        app.scroll_diff_down(12);
        app.scroll_diff_up(5);
        assert_eq!(app.diff_scroll, 7);
        app.select_next();
        assert_eq!(app.diff_scroll, 0);
    }

    #[test]
    fn summary_and_footer_reflect_plan_and_secret_mode() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("create", Action::Create),
            resource_with_action("update", Action::Update),
            resource_with_action("delete", Action::Delete),
            resource_with_action("replace", Action::Replace),
            resource("noop"),
        ]);
        let mut app = App::new(graph, "plan.json");

        assert_eq!(
            app.summary_header(),
            "tfscope • plan.json | +1 create  ~1 update  -1 delete  -/+1 replace  (1 no-op)"
        );
        assert!(app.footer_text().contains("s: secrets [MASKED]"));
        app.toggle_secrets();
        assert!(app.footer_text().contains("s: secrets [REVEALED]"));
    }

    #[test]
    fn focus_cycles_and_blast_selection_jumps_to_resource() {
        let graph = DependencyGraph::new(vec![
            resource_with_dependencies("root", Action::NoOp, &[]),
            resource_with_dependencies("dependent", Action::Update, &["root"]),
        ]);
        let mut app = App::new(graph, "test.json");

        assert_eq!(app.focused_pane, FocusPane::Resources);
        app.focus_next();
        app.focus_next();
        assert_eq!(app.focused_pane, FocusPane::BlastRadius);
        assert_eq!(app.downstream_entries.len(), 2);

        app.select_blast_next();
        app.jump_to_selected_blast();
        assert_eq!(app.selected_resource().unwrap().address, "dependent");
        assert_eq!(app.focused_pane, FocusPane::Resources);
    }

    #[test]
    fn fuzzy_search_matches_resource_types_and_clears_safely() {
        let graph = DependencyGraph::new(vec![
            resource_with_type("module.app.service", "aws_instance", Action::Update, &[]),
            resource_with_type("aws_s3_bucket.logs", "aws_s3_bucket", Action::Delete, &[]),
        ]);
        let mut app = App::new(graph, "test.json");

        app.begin_search();
        for character in "instance".chars() {
            app.append_search_char(character);
        }
        assert_eq!(app.visible_addresses(), &["module.app.service".to_owned()]);
        assert_eq!(
            app.selected_resource().unwrap().address,
            "module.app.service"
        );

        app.cancel_search();
        assert!(!app.search_active);
        assert!(app.search_query.is_empty());
        assert_eq!(app.visible_addresses().len(), 2);
    }

    #[test]
    fn action_filters_combine_and_reset_selection_bounds() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("create", Action::Create),
            resource_with_action("update", Action::Update),
            resource_with_action("delete", Action::Delete),
            resource_with_action("replace", Action::Replace),
            resource("noop"),
        ]);
        let mut app = App::new(graph, "test.json");

        app.select_last();
        app.toggle_action_filter(0);
        assert_eq!(app.visible_addresses(), &["create".to_owned()]);
        assert_eq!(app.selected_resource().unwrap().address, "create");
        app.toggle_action_filter(2);
        assert_eq!(
            app.visible_addresses(),
            &["create".to_owned(), "delete".to_owned()]
        );
        assert!(app.resources_title().contains("[filter: +,-]"));
        app.reset_action_filters();
        assert_eq!(app.visible_addresses().len(), 5);
    }

    #[test]
    fn no_matches_leave_selection_empty_and_navigation_safe() {
        let graph = DependencyGraph::new(vec![resource("one"), resource("two")]);
        let mut app = App::new(graph, "test.json");

        app.begin_search();
        for character in "missing".chars() {
            app.append_search_char(character);
        }
        assert!(app.visible_addresses().is_empty());
        assert!(app.selected_resource().is_none());
        app.select_next();
        app.select_previous();
        assert!(app.list_state.selected().is_none());
    }

    #[test]
    fn simulated_taints_toggle_and_clear_with_the_selected_resource() {
        let graph = DependencyGraph::new(vec![
            resource_with_dependencies("root", Action::NoOp, &[]),
            resource_with_dependencies("dependent", Action::NoOp, &["root"]),
        ]);
        let mut app = App::new(graph, "state.json");

        app.toggle_simulated_taint();
        assert!(app.simulated_taints.contains("root"));
        assert!(app
            .summary_header()
            .contains("SIM: 2 affected (D to clear)"));
        assert!(app.footer_text().contains("d: sim taint"));

        app.toggle_simulated_taint();
        assert!(app.simulated_taints.is_empty());
        assert!(!app.summary_header().contains("SIM:"));

        app.toggle_simulated_taint();
        app.clear_simulated_taints();
        assert!(app.simulated_taints.is_empty());
    }
}
