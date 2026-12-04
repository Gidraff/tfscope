use crate::graph::DependencyGraph;
use crate::parser::ResourceNode;
use ratatui::widgets::ListState;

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
    addresses: Vec<String>,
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
            addresses,
            selected: 0,
            blast_selected: 0,
            list_state,
        };
        app.refresh_blast_entries();
        app
    }

    pub fn selected_resource(&self) -> Option<&ResourceNode> {
        self.addresses
            .get(self.selected)
            .and_then(|address| self.graph.resource(address))
    }

    pub fn select_next(&mut self) {
        if !self.addresses.is_empty() {
            self.selected = (self.selected + 1).min(self.addresses.len() - 1);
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
        if !self.addresses.is_empty() {
            self.selected = self.addresses.len() - 1;
            self.sync_selection();
        }
    }

    pub fn toggle_secrets(&mut self) {
        self.show_secrets = !self.show_secrets;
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
            Some(self.upstream_entries[self.blast_selected].address.as_str())
        } else {
            self.downstream_entries
                .get(self.blast_selected - self.upstream_entries.len())
                .map(|entry| entry.address.as_str())
        };
        let Some(address) = address else {
            return;
        };
        if let Some(selected) = self
            .addresses
            .iter()
            .position(|candidate| candidate == address)
        {
            self.selected = selected;
            self.focused_pane = FocusPane::Resources;
            self.sync_selection();
        }
    }

    pub fn summary_header(&self) -> String {
        let counts = &self.action_counts;
        format!(
            "tfscope • {} | +{} create  ~{} update  -{} delete  -/+{} replace  ({} no-op)",
            self.source_name,
            counts.create,
            counts.update,
            counts.delete,
            counts.replace,
            counts.no_op
        )
    }

    pub fn footer_text(&self) -> String {
        format!(
            "j/k: nav • Tab/h/l: pane • Enter: jump • J/K: diff • /: filter • 1-4: actions • s: secrets [{}] • e: export • q: quit",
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
            .select((!self.addresses.is_empty()).then_some(self.selected));
    }

    fn refresh_blast_entries(&mut self) {
        self.blast_selected = 0;
        let Some(address) = self.addresses.get(self.selected).cloned() else {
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
        ResourceNode {
            address: address.to_owned(),
            resource_type: "test_resource".to_owned(),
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
}
