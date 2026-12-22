use crate::graph::{is_high_risk, DependencyGraph, SimulationResult};
use crate::parser::{Action, ResourceNode};
use nucleo_matcher::{
    pattern::{CaseMatching, Normalization, Pattern},
    Config, Matcher, Utf32Str,
};
use ratatui::widgets::ListState;
use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::HashSet, fs, time::Instant};

use color_eyre::Result;

use crate::tui::components::{impact_report, RiskReportEntry};

const INSPECTION_HISTORY_LIMIT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPane {
    Resources,
    Diff,
    BlastRadius,
    Topology,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlastEntry {
    pub address: String,
    pub depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopologyDirection {
    Upstream,
    Center,
    Downstream,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopologyEntry {
    pub address: String,
    pub depth: usize,
    pub direction: TopologyDirection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceListRow {
    ModuleHeader {
        module: String,
        collapsed: bool,
        action_summary: String,
    },
    Resource {
        address: String,
        indented: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SelectionKey {
    Module(String),
    Resource(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaletteAction {
    ExportImpact,
    SortByRisk,
    ClearTaints,
    CollapseAll,
    ExpandAll,
    ToggleModuleGrouping,
    ToggleTopology,
    ResetFilters,
    ToggleSecrets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteCommand {
    pub name: &'static str,
    pub description: &'static str,
    search_terms: &'static str,
    action: PaletteAction,
}

const PALETTE_COMMANDS: [PaletteCommand; 9] = [
    PaletteCommand {
        name: "Export impact report",
        description: "Write tfscope-impact.md for the selected resource",
        search_terms: "export report markdown impact e",
        action: PaletteAction::ExportImpact,
    },
    PaletteCommand {
        name: "Sort by risk",
        description: "Show higher-risk resources first",
        search_terms: "sort risk score r",
        action: PaletteAction::SortByRisk,
    },
    PaletteCommand {
        name: "Clear simulated taints",
        description: "Remove all simulated taints",
        search_terms: "clear taints simulation d",
        action: PaletteAction::ClearTaints,
    },
    PaletteCommand {
        name: "Collapse all modules",
        description: "Collapse every module group",
        search_terms: "collapse all modules c",
        action: PaletteAction::CollapseAll,
    },
    PaletteCommand {
        name: "Expand all modules",
        description: "Expand every module group",
        search_terms: "expand all modules c",
        action: PaletteAction::ExpandAll,
    },
    PaletteCommand {
        name: "Toggle module grouping",
        description: "Group resources by Terraform module",
        search_terms: "group modules tree m",
        action: PaletteAction::ToggleModuleGrouping,
    },
    PaletteCommand {
        name: "Toggle dependency topology",
        description: "Show the local dependency graph",
        search_terms: "topology graph dependencies g",
        action: PaletteAction::ToggleTopology,
    },
    PaletteCommand {
        name: "Reset filters",
        description: "Clear filters and risk sorting",
        search_terms: "reset filters clear sorting 0",
        action: PaletteAction::ResetFilters,
    },
    PaletteCommand {
        name: "Toggle secret visibility",
        description: "Toggle sensitive-value redaction",
        search_terms: "toggle secrets redaction sensitive s",
        action: PaletteAction::ToggleSecrets,
    },
];

pub struct App {
    pub graph: DependencyGraph,
    pub source_name: String,
    pub action_counts: ActionCounts,
    pub show_secrets: bool,
    pub diff_scroll: u16,
    pub focused_pane: FocusPane,
    help_visible: bool,
    palette_active: bool,
    palette_query: String,
    palette_match_indices: Vec<usize>,
    palette_selected: usize,
    topology_mode: bool,
    pub topology_entries: Vec<TopologyEntry>,
    topology_selected: usize,
    pub topology_list_state: ListState,
    pub upstream_entries: Vec<BlastEntry>,
    pub downstream_entries: Vec<BlastEntry>,
    pub search_query: String,
    pub search_active: bool,
    pub action_filters: [bool; 4],
    pub drift_filter: bool,
    pub simulated_taints: HashSet<String>,
    pub group_by_module: bool,
    pub collapsed_modules: HashSet<String>,
    risk_scores: HashMap<String, u8>,
    sort_by_risk: bool,
    export_status: Option<(String, Instant)>,
    watching: bool,
    last_reloaded: Option<String>,
    watch_warning: Option<String>,
    addresses: Vec<String>,
    visible_addresses: Vec<String>,
    visible_rows: Vec<ResourceListRow>,
    matcher: Matcher,
    match_buffer: Vec<char>,
    selected: usize,
    blast_selected: usize,
    pub list_state: ListState,
    inspection_history: Vec<String>,
    history_position: usize,
    history_recording_suspended: bool,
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
        let action_counts = action_counts(&graph);
        let risk_scores = graph
            .resources()
            .map(|resource| {
                (
                    resource.address.clone(),
                    graph.risk_score(&resource.address),
                )
            })
            .collect();
        let addresses = graph
            .resources()
            .map(|resource| resource.address.clone())
            .collect::<Vec<_>>();
        let mut list_state = ListState::default();
        list_state.select((!addresses.is_empty()).then_some(0));
        let inspection_history = addresses.first().cloned().into_iter().collect();
        let mut app = Self {
            graph,
            source_name: source_name.into(),
            action_counts,
            show_secrets: false,
            diff_scroll: 0,
            focused_pane: FocusPane::Resources,
            help_visible: false,
            palette_active: false,
            palette_query: String::new(),
            palette_match_indices: (0..PALETTE_COMMANDS.len()).collect(),
            palette_selected: 0,
            topology_mode: false,
            topology_entries: Vec::new(),
            topology_selected: 0,
            topology_list_state: ListState::default(),
            upstream_entries: Vec::new(),
            downstream_entries: Vec::new(),
            visible_addresses: addresses.clone(),
            visible_rows: addresses
                .iter()
                .map(|address| ResourceListRow::Resource {
                    address: address.clone(),
                    indented: false,
                })
                .collect(),
            addresses,
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            match_buffer: Vec::new(),
            search_query: String::new(),
            search_active: false,
            action_filters: [false; 4],
            drift_filter: false,
            simulated_taints: HashSet::new(),
            group_by_module: false,
            collapsed_modules: HashSet::new(),
            risk_scores,
            sort_by_risk: false,
            export_status: None,
            watching: false,
            last_reloaded: None,
            watch_warning: None,
            selected: 0,
            blast_selected: 0,
            list_state,
            inspection_history,
            history_position: 0,
            history_recording_suspended: false,
        };
        app.refresh_blast_entries();
        app
    }

    pub fn reload_graph(&mut self, graph: DependencyGraph) {
        let selection = self.selection_key();
        self.action_counts = action_counts(&graph);
        self.risk_scores = graph
            .resources()
            .map(|resource| {
                (
                    resource.address.clone(),
                    graph.risk_score(&resource.address),
                )
            })
            .collect();
        self.addresses = graph
            .resources()
            .map(|resource| resource.address.clone())
            .collect();
        self.graph = graph;
        self.refresh_visible_addresses_from(selection);
        self.inspection_history = self
            .selected_resource()
            .map(|resource| vec![resource.address.clone()])
            .unwrap_or_default();
        self.history_position = 0;
    }

    pub fn enable_watching(&mut self) {
        self.watching = true;
    }

    pub fn record_reload(&mut self) {
        self.last_reloaded = Some(current_time_hms());
        self.watch_warning = None;
    }

    pub fn set_watch_warning(&mut self, warning: String) {
        self.watch_warning = Some(warning);
    }

    pub fn selected_resource(&self) -> Option<&ResourceNode> {
        let ResourceListRow::Resource { address, .. } = self.visible_rows.get(self.selected)?
        else {
            return None;
        };
        self.graph.resource(address)
    }

    pub fn visible_rows(&self) -> &[ResourceListRow] {
        &self.visible_rows
    }

    pub fn selected_module(&self) -> Option<&str> {
        match self.visible_rows.get(self.selected)? {
            ResourceListRow::ModuleHeader { module, .. } => Some(module),
            ResourceListRow::Resource { .. } => None,
        }
    }

    fn selection_key(&self) -> Option<SelectionKey> {
        match self.visible_rows.get(self.selected)? {
            ResourceListRow::ModuleHeader { module, .. } => {
                Some(SelectionKey::Module(module.clone()))
            }
            ResourceListRow::Resource { address, .. } => {
                Some(SelectionKey::Resource(address.clone()))
            }
        }
    }

    fn resource_row_index(&self, address: &str) -> Option<usize> {
        self.visible_rows.iter().position(|row| {
            matches!(row, ResourceListRow::Resource { address: row_address, .. } if row_address == address)
        })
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

    pub fn toggle_module_grouping(&mut self) {
        let selection = self.selection_key();
        self.group_by_module = !self.group_by_module;
        self.rebuild_visible_rows(selection);
    }

    pub fn toggle_selected_module(&mut self) {
        let Some(module) = self.selected_module().map(str::to_owned) else {
            return;
        };
        if !self.collapsed_modules.remove(&module) {
            self.collapsed_modules.insert(module.clone());
        }
        self.rebuild_visible_rows(Some(SelectionKey::Module(module)));
    }

    pub fn collapse_all_modules(&mut self) {
        let selection = self.selection_key();
        self.collapsed_modules = self
            .addresses
            .iter()
            .map(|address| module_group(address))
            .collect();
        self.rebuild_visible_rows(selection);
    }

    pub fn expand_all_modules(&mut self) {
        let selection = self.selection_key();
        self.collapsed_modules.clear();
        self.rebuild_visible_rows(selection);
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
        self.sort_by_risk = false;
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
        self.drift_filter = false;
        self.refresh_visible_addresses();
    }

    pub fn reset_all_filters(&mut self) {
        self.search_query.clear();
        self.search_active = false;
        self.sort_by_risk = false;
        self.reset_action_filters();
    }

    pub fn toggle_risk_sort(&mut self) {
        self.sort_by_risk = !self.sort_by_risk;
        self.refresh_visible_addresses();
    }

    pub fn toggle_drift_filter(&mut self) {
        self.drift_filter = !self.drift_filter;
        self.refresh_visible_addresses();
    }

    pub fn risk_sort_enabled(&self) -> bool {
        self.sort_by_risk
    }

    pub fn is_high_risk(&self, address: &str) -> bool {
        self.risk_scores
            .get(address)
            .is_some_and(|score| is_high_risk(*score))
    }

    pub fn has_action_filters(&self) -> bool {
        self.action_filters.iter().any(|&active| active) || self.drift_filter
    }

    pub fn export_impact_report(&mut self) -> Result<()> {
        let Some(resource) = self.selected_resource().cloned() else {
            self.export_status = Some((
                "Select a resource to export an impact report".to_owned(),
                Instant::now(),
            ));
            return Ok(());
        };
        let simulation = (!self.simulated_taints.is_empty()).then(|| self.simulation_result());
        let high_risk_resources = self.high_risk_report_entries();
        let report = impact_report(
            &resource,
            &self.upstream_entries,
            &self.downstream_entries,
            simulation.as_ref(),
            &high_risk_resources,
        );
        let path = "tfscope-impact.md";
        fs::write(path, report)?;
        self.export_status = Some((format!("Exported blast radius to {path}"), Instant::now()));
        Ok(())
    }

    fn high_risk_report_entries(&self) -> Vec<RiskReportEntry> {
        let mut entries = self
            .graph
            .resources()
            .filter_map(|resource| {
                if !self.is_high_risk(&resource.address) {
                    return None;
                }
                let assessment = self.graph.risk_assessment(&resource.address)?;
                Some(RiskReportEntry {
                    address: resource.address.clone(),
                    action: resource.action.clone(),
                    score: assessment.score,
                    reasons: assessment.reasons,
                    downstream_count: assessment.downstream_count,
                })
            })
            .collect::<Vec<_>>();
        entries.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.address.cmp(&right.address))
        });
        entries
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
            .filter(|(active, _)| *active)
            .map(|(_, symbol)| symbol.to_owned())
            .chain(self.drift_filter.then(|| {
                let count = self
                    .graph
                    .resources()
                    .filter(|resource| resource.drifted)
                    .count();
                format!("5: drift ({count})")
            }))
            .collect::<Vec<_>>();
        (!active.is_empty()).then(|| active.join(","))
    }

    fn refresh_visible_addresses(&mut self) {
        self.refresh_visible_addresses_from(self.selection_key());
    }

    fn refresh_visible_addresses_from(&mut self, selection: Option<SelectionKey>) {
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
            if self.drift_filter && !resource.drifted {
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
            let risk_score = self.risk_scores.get(address).copied().unwrap_or_default();
            matches.push((address.clone(), score, risk_score));
        }

        if self.sort_by_risk {
            matches.sort_by(|left, right| {
                right
                    .2
                    .cmp(&left.2)
                    .then_with(|| right.1.cmp(&left.1))
                    .then_with(|| left.0.cmp(&right.0))
            });
        } else if pattern.is_some() {
            matches.sort_by(|left, right| right.1.cmp(&left.1));
        }
        self.visible_addresses = matches.into_iter().map(|(address, _, _)| address).collect();
        self.rebuild_visible_rows(selection);
    }

    fn rebuild_visible_rows(&mut self, selection: Option<SelectionKey>) {
        if !self.group_by_module {
            self.visible_rows = self
                .visible_addresses
                .iter()
                .map(|address| ResourceListRow::Resource {
                    address: address.clone(),
                    indented: false,
                })
                .collect();
        } else {
            let mut groups = BTreeMap::<String, Vec<String>>::new();
            for address in &self.visible_addresses {
                groups
                    .entry(module_group(address))
                    .or_default()
                    .push(address.clone());
            }
            let mut groups: Vec<_> = groups.into_iter().collect();
            if self.sort_by_risk {
                groups.sort_by(|(left, left_addresses), (right, right_addresses)| {
                    let left_score = left_addresses
                        .iter()
                        .filter_map(|address| self.risk_scores.get(address))
                        .max();
                    let right_score = right_addresses
                        .iter()
                        .filter_map(|address| self.risk_scores.get(address))
                        .max();
                    right_score.cmp(&left_score).then_with(|| left.cmp(right))
                });
            } else {
                groups.sort_by(
                    |(left, _), (right, _)| match (left.as_str(), right.as_str()) {
                        ("root", "root") => std::cmp::Ordering::Equal,
                        ("root", _) => std::cmp::Ordering::Less,
                        (_, "root") => std::cmp::Ordering::Greater,
                        _ => left.cmp(right),
                    },
                );
            }

            let expand_matches = !self.search_query.is_empty()
                || self.action_filters.iter().any(|active| *active)
                || self.drift_filter;
            self.visible_rows.clear();
            for (module, addresses) in groups {
                let collapsed = self.collapsed_modules.contains(&module) && !expand_matches;
                let action_summary = self.module_action_summary(&addresses);
                self.visible_rows.push(ResourceListRow::ModuleHeader {
                    module,
                    collapsed,
                    action_summary,
                });
                if !collapsed {
                    self.visible_rows
                        .extend(
                            addresses
                                .into_iter()
                                .map(|address| ResourceListRow::Resource {
                                    address,
                                    indented: true,
                                }),
                        );
                }
            }
        }

        self.selected = selection
            .and_then(|selection| self.selection_index(selection))
            .unwrap_or(0);
        self.sync_selection();
    }

    fn selection_index(&self, selection: SelectionKey) -> Option<usize> {
        match selection {
            SelectionKey::Module(module) => self.visible_rows.iter().position(
                |row| matches!(row, ResourceListRow::ModuleHeader { module: name, .. } if name == &module),
            ),
            SelectionKey::Resource(address) => self.resource_row_index(&address).or_else(|| {
                if self.group_by_module {
                    let module = module_group(&address);
                    self.visible_rows.iter().position(
                        |row| matches!(row, ResourceListRow::ModuleHeader { module: name, .. } if name == &module),
                    )
                } else {
                    None
                }
            }),
        }
    }

    fn module_action_summary(&self, addresses: &[String]) -> String {
        let mut counts = ActionCounts::default();
        for address in addresses {
            if let Some(resource) = self.graph.resource(address) {
                match resource.action {
                    Action::Create => counts.create += 1,
                    Action::Update => counts.update += 1,
                    Action::Delete => counts.delete += 1,
                    Action::Replace => counts.replace += 1,
                    Action::NoOp | Action::Read => {}
                }
            }
        }
        let summary = [
            (counts.create, "+"),
            (counts.update, "~"),
            (counts.delete, "-"),
            (counts.replace, "-/+"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, symbol)| format!("{symbol}{count}"))
        .collect::<Vec<_>>()
        .join(" ");
        if summary.is_empty() {
            "no changes".to_owned()
        } else {
            summary
        }
    }

    pub fn select_next(&mut self) {
        if !self.visible_rows.is_empty() {
            self.selected = (self.selected + 1).min(self.visible_rows.len() - 1);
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
        if !self.visible_rows.is_empty() {
            self.selected = self.visible_rows.len() - 1;
            self.sync_selection();
        }
    }

    pub fn toggle_secrets(&mut self) {
        self.show_secrets = !self.show_secrets;
    }

    pub fn toggle_help(&mut self) {
        self.help_visible = !self.help_visible;
    }

    pub fn help_visible(&self) -> bool {
        self.help_visible
    }

    pub fn begin_palette(&mut self) {
        self.palette_active = true;
        self.palette_query.clear();
        self.refresh_palette_matches();
    }

    pub fn command_palette_active(&self) -> bool {
        self.palette_active
    }

    pub fn palette_query(&self) -> &str {
        &self.palette_query
    }

    pub fn palette_matches(&self) -> impl Iterator<Item = PaletteCommand> + '_ {
        self.palette_match_indices
            .iter()
            .map(|&index| PALETTE_COMMANDS[index])
    }

    pub fn palette_selected_index(&self) -> Option<usize> {
        (!self.palette_match_indices.is_empty()).then_some(self.palette_selected)
    }

    pub fn append_palette_char(&mut self, character: char) {
        self.palette_query.push(character);
        self.refresh_palette_matches();
    }

    pub fn backspace_palette(&mut self) {
        self.palette_query.pop();
        self.refresh_palette_matches();
    }

    pub fn select_palette_next(&mut self) {
        if !self.palette_match_indices.is_empty() {
            self.palette_selected =
                (self.palette_selected + 1).min(self.palette_match_indices.len() - 1);
        }
    }

    pub fn select_palette_previous(&mut self) {
        self.palette_selected = self.palette_selected.saturating_sub(1);
    }

    pub fn cancel_palette(&mut self) {
        self.palette_active = false;
        self.palette_query.clear();
        self.refresh_palette_matches();
    }

    pub fn execute_palette_command(&mut self) -> Result<()> {
        let command = self
            .palette_selected_index()
            .map(|selected| PALETTE_COMMANDS[self.palette_match_indices[selected]].action);
        self.cancel_palette();

        match command {
            Some(PaletteAction::ExportImpact) => self.export_impact_report()?,
            Some(PaletteAction::SortByRisk) => {
                if !self.risk_sort_enabled() {
                    self.toggle_risk_sort();
                }
            }
            Some(PaletteAction::ClearTaints) => self.clear_simulated_taints(),
            Some(PaletteAction::CollapseAll) => self.collapse_all_modules(),
            Some(PaletteAction::ExpandAll) => self.expand_all_modules(),
            Some(PaletteAction::ToggleModuleGrouping) => self.toggle_module_grouping(),
            Some(PaletteAction::ToggleTopology) => self.toggle_topology_view(),
            Some(PaletteAction::ResetFilters) => self.reset_all_filters(),
            Some(PaletteAction::ToggleSecrets) => self.toggle_secrets(),
            None => {}
        }
        Ok(())
    }

    pub fn toggle_topology_view(&mut self) {
        self.topology_mode = !self.topology_mode;
        self.focused_pane = if self.topology_mode {
            FocusPane::Topology
        } else {
            FocusPane::Resources
        };
        self.select_topology_center();
    }

    pub fn topology_view_enabled(&self) -> bool {
        self.topology_mode
    }

    pub fn topology_selected_address(&self) -> Option<&str> {
        self.topology_entries
            .get(self.topology_selected)
            .map(|entry| entry.address.as_str())
    }

    pub fn select_topology_next(&mut self) {
        if !self.topology_entries.is_empty() {
            self.topology_selected =
                (self.topology_selected + 1).min(self.topology_entries.len() - 1);
            self.topology_list_state
                .select(Some(self.topology_selected));
        }
    }

    pub fn select_topology_previous(&mut self) {
        self.topology_selected = self.topology_selected.saturating_sub(1);
        self.topology_list_state
            .select((!self.topology_entries.is_empty()).then_some(self.topology_selected));
    }

    pub fn recenter_on_topology_selection(&mut self) {
        let Some(address) = self.topology_selected_address().map(str::to_owned) else {
            return;
        };
        let is_current = self
            .selected_resource()
            .is_some_and(|resource| resource.address == address);
        if !is_current {
            self.select_resource_address(&address);
        }
    }

    pub fn history_back(&mut self) -> bool {
        if self.history_position == 0 {
            return false;
        }
        let target = self.history_position - 1;
        let address = self.inspection_history[target].clone();
        self.navigate_history_to(target, &address)
    }

    pub fn history_forward(&mut self) -> bool {
        if self.history_position + 1 >= self.inspection_history.len() {
            return false;
        }
        let target = self.history_position + 1;
        let address = self.inspection_history[target].clone();
        self.navigate_history_to(target, &address)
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
        if self.topology_mode {
            self.focused_pane = match self.focused_pane {
                FocusPane::Resources => FocusPane::Topology,
                _ => FocusPane::Resources,
            };
            return;
        }
        self.focused_pane = match self.focused_pane {
            FocusPane::Resources => FocusPane::Diff,
            FocusPane::Diff => FocusPane::BlastRadius,
            FocusPane::BlastRadius => FocusPane::Resources,
            FocusPane::Topology => FocusPane::Resources,
        };
    }

    pub fn focus_previous(&mut self) {
        if self.topology_mode {
            self.focused_pane = match self.focused_pane {
                FocusPane::Resources => FocusPane::Topology,
                _ => FocusPane::Resources,
            };
            return;
        }
        self.focused_pane = match self.focused_pane {
            FocusPane::Resources => FocusPane::BlastRadius,
            FocusPane::Diff => FocusPane::Resources,
            FocusPane::BlastRadius => FocusPane::Diff,
            FocusPane::Topology => FocusPane::Resources,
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
        if self.group_by_module {
            self.collapsed_modules.remove(&module_group(&address));
            self.rebuild_visible_rows(Some(SelectionKey::Resource(address.clone())));
        }
        if let Some(selected) = self.resource_row_index(&address) {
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
        if self.watching {
            let status = self.last_reloaded.as_ref().map_or_else(
                || "waiting for changes".to_owned(),
                |time| format!("reloaded {time}"),
            );
            summary.push_str(&format!(" | WATCHING • {status}"));
            if let Some(warning) = &self.watch_warning {
                summary.push_str(&format!(" | WARNING: {warning}"));
            }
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
        if self.topology_mode {
            return "j/k: select connected node • Enter: re-center • Tab: pane • g: close topology • [ ]: history • : / Ctrl+p: palette • ?: help • q: quit".to_owned();
        }
        format!(
            "j/k: nav • Tab/h/l: pane • Enter: jump/toggle • J/K: diff • /: filter • 1-4: actions • 5: drift • r: sort risk [{}] • m: modules • Space: toggle • c/C: collapse/expand • d: sim taint • D: clear • s: secrets [{}] • e: export • g: topology • [ ]: history • : / Ctrl+p: palette • ?: help • q: quit",
            if self.sort_by_risk { "ON" } else { "OFF" },
            if self.show_secrets { "REVEALED" } else { "MASKED" }
        )
    }

    fn sync_selection(&mut self) {
        self.diff_scroll = 0;
        self.refresh_blast_entries();
        self.list_state
            .select((!self.visible_rows.is_empty()).then_some(self.selected));
        self.record_inspection();
    }

    fn select_resource_address(&mut self, address: &str) -> bool {
        if !self
            .visible_addresses
            .iter()
            .any(|candidate| candidate == address)
        {
            self.reset_all_filters();
        }
        if self.group_by_module {
            self.collapsed_modules.remove(&module_group(address));
            self.rebuild_visible_rows(Some(SelectionKey::Resource(address.to_owned())));
        }
        let Some(index) = self.resource_row_index(address) else {
            return false;
        };
        self.selected = index;
        self.sync_selection();
        true
    }

    fn record_inspection(&mut self) {
        if self.history_recording_suspended {
            return;
        }
        let Some(address) = self
            .selected_resource()
            .map(|resource| resource.address.clone())
        else {
            return;
        };
        if self.inspection_history.get(self.history_position) == Some(&address) {
            return;
        }

        self.inspection_history.truncate(self.history_position + 1);
        self.inspection_history.push(address);
        if self.inspection_history.len() > INSPECTION_HISTORY_LIMIT {
            self.inspection_history.remove(0);
        }
        self.history_position = self.inspection_history.len().saturating_sub(1);
    }

    fn refresh_palette_matches(&mut self) {
        let pattern = (!self.palette_query.is_empty()).then(|| {
            Pattern::parse(
                &self.palette_query,
                CaseMatching::Ignore,
                Normalization::Smart,
            )
        });
        let mut matches = Vec::new();

        for (index, command) in PALETTE_COMMANDS.iter().enumerate() {
            let score = if let Some(pattern) = &pattern {
                let haystack = format!(
                    "{} {} {}",
                    command.name, command.search_terms, command.description
                );
                let haystack = Utf32Str::new(&haystack, &mut self.match_buffer);
                let Some(score) = pattern.score(haystack, &mut self.matcher) else {
                    continue;
                };
                score
            } else {
                0
            };
            matches.push((index, score));
        }

        matches.sort_by(|(left_index, left_score), (right_index, right_score)| {
            right_score
                .cmp(left_score)
                .then_with(|| left_index.cmp(right_index))
        });
        self.palette_match_indices = matches.into_iter().map(|(index, _)| index).collect();
        self.palette_selected = 0;
    }

    fn navigate_history_to(&mut self, position: usize, address: &str) -> bool {
        self.history_position = position;
        self.history_recording_suspended = true;
        let selected = self.select_resource_address(address);
        self.history_recording_suspended = false;
        selected
    }

    fn select_topology_center(&mut self) {
        self.topology_selected = self
            .topology_entries
            .iter()
            .position(|entry| entry.direction == TopologyDirection::Center)
            .unwrap_or(0);
        self.topology_list_state
            .select((!self.topology_entries.is_empty()).then_some(self.topology_selected));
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
        let Some(address) = self
            .selected_resource()
            .map(|resource| resource.address.clone())
        else {
            self.upstream_entries.clear();
            self.downstream_entries.clear();
            self.topology_entries.clear();
            self.topology_selected = 0;
            self.topology_list_state.select(None);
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
        self.topology_entries = self
            .upstream_entries
            .iter()
            .rev()
            .map(|entry| TopologyEntry {
                address: entry.address.clone(),
                depth: entry.depth,
                direction: TopologyDirection::Upstream,
            })
            .chain(std::iter::once(TopologyEntry {
                address: address.clone(),
                depth: 0,
                direction: TopologyDirection::Center,
            }))
            .chain(
                self.downstream_entries
                    .iter()
                    .skip(1)
                    .map(|entry| TopologyEntry {
                        address: entry.address.clone(),
                        depth: entry.depth,
                        direction: TopologyDirection::Downstream,
                    }),
            )
            .collect();
        self.select_topology_center();
    }
}

fn action_counts(graph: &DependencyGraph) -> ActionCounts {
    let mut counts = ActionCounts::default();
    for resource in graph.resources() {
        match resource.action {
            Action::Create => counts.create += 1,
            Action::Update => counts.update += 1,
            Action::Delete => counts.delete += 1,
            Action::Replace => counts.replace += 1,
            Action::NoOp => counts.no_op += 1,
            Action::Read => {}
        }
    }
    counts
}

fn current_time_hms() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3_600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn module_group(address: &str) -> String {
    address
        .strip_prefix("module.")
        .and_then(|address| address.split('.').next())
        .map_or_else(|| "root".to_owned(), |module| format!("module.{module}"))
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

    fn resource_with_drift(address: &str) -> ResourceNode {
        let mut resource = resource(address);
        resource.drifted = true;
        resource
    }

    fn resource_with_drift_action(address: &str, action: Action) -> ResourceNode {
        let mut resource = resource_with_action(address, action);
        resource.drifted = true;
        resource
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
            drifted: false,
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
    fn risk_sort_orders_highest_risk_first_and_toggles_back_to_default() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_instance.normal", Action::Update),
            resource_with_type("aws_kms_key.root", "aws_kms_key", Action::Update, &[]),
            resource_with_action("aws_instance.delete", Action::Delete),
            resource_with_dependencies(
                "aws_instance.dep_a",
                Action::NoOp,
                &["aws_instance.delete"],
            ),
            resource_with_dependencies("aws_instance.dep_b", Action::NoOp, &["aws_instance.dep_a"]),
            resource_with_dependencies("aws_instance.dep_c", Action::NoOp, &["aws_instance.dep_b"]),
        ]);
        let mut app = App::new(graph, "test.json");
        let original_order = app.visible_addresses.clone();

        app.toggle_risk_sort();
        assert!(app.risk_sort_enabled());
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_instance.normal"
        );
        assert_eq!(
            app.visible_addresses,
            [
                "aws_instance.delete",
                "aws_kms_key.root",
                "aws_instance.normal",
                "aws_instance.dep_a",
                "aws_instance.dep_b",
                "aws_instance.dep_c",
            ]
        );

        app.toggle_risk_sort();
        assert!(!app.risk_sort_enabled());
        assert_eq!(app.visible_addresses, original_order);
    }

    #[test]
    fn resetting_filters_clears_risk_sort_and_restores_default_order() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_instance.normal", Action::Update),
            resource_with_type("aws_kms_key.root", "aws_kms_key", Action::Update, &[]),
        ]);
        let mut app = App::new(graph, "test.json");

        app.toggle_risk_sort();
        app.reset_all_filters();

        assert!(!app.risk_sort_enabled());
        assert_eq!(
            app.visible_addresses,
            ["aws_instance.normal", "aws_kms_key.root"]
        );
    }

    #[test]
    fn drift_filter_shows_only_drifted_resources_and_toggles_off() {
        let graph = DependencyGraph::new(vec![
            resource_with_drift("aws_instance.drifted"),
            resource_with_action("aws_instance.changed", Action::Update),
            resource("aws_instance.unchanged"),
        ]);
        let mut app = App::new(graph, "refresh-only.json");

        app.toggle_drift_filter();

        assert_eq!(app.visible_addresses, ["aws_instance.drifted"]);
        assert!(app.resources_title().contains("[filter: 5: drift (1)]"));

        app.toggle_drift_filter();

        assert_eq!(
            app.visible_addresses,
            [
                "aws_instance.drifted",
                "aws_instance.changed",
                "aws_instance.unchanged",
            ]
        );
        assert!(!app.resources_title().contains("[filter:"));
    }

    #[test]
    fn drift_filter_combines_with_action_filter_and_resets_with_all_filters() {
        let graph = DependencyGraph::new(vec![
            resource_with_drift_action("aws_instance.drifted_update", Action::Update),
            resource_with_drift("aws_instance.drifted_noop"),
            resource_with_action("aws_instance.ordinary_update", Action::Update),
        ]);
        let mut app = App::new(graph, "refresh-only.json");

        app.toggle_drift_filter();
        assert_eq!(
            app.visible_addresses,
            ["aws_instance.drifted_update", "aws_instance.drifted_noop"]
        );

        app.toggle_action_filter(1);
        assert_eq!(app.visible_addresses, ["aws_instance.drifted_update"]);

        app.reset_all_filters();
        assert_eq!(app.visible_addresses.len(), 3);
        assert!(!app.has_action_filters());
    }

    #[test]
    fn risk_sort_reorders_module_groups_by_their_highest_risk_resource() {
        let graph = DependencyGraph::new(vec![
            resource_with_type(
                "module.routine.aws_instance.web",
                "aws_instance",
                Action::Update,
                &[],
            ),
            resource_with_type(
                "module.critical.aws_db_instance.orders",
                "aws_db_instance",
                Action::Update,
                &[],
            ),
        ]);
        let mut app = App::new(graph, "test.json");

        app.toggle_module_grouping();
        app.toggle_risk_sort();

        assert!(matches!(
            &app.visible_rows[0],
            ResourceListRow::ModuleHeader { module, .. } if module == "module.critical"
        ));
    }

    #[test]
    fn cancelling_search_clears_risk_sort() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_instance.normal", Action::Update),
            resource_with_type("aws_kms_key.root", "aws_kms_key", Action::Update, &[]),
        ]);
        let mut app = App::new(graph, "test.json");

        app.toggle_risk_sort();
        app.begin_search();
        app.append_search_char('k');
        app.cancel_search();

        assert!(!app.risk_sort_enabled());
        assert_eq!(
            app.visible_addresses,
            ["aws_instance.normal", "aws_kms_key.root"]
        );
    }

    #[test]
    fn high_risk_report_entries_include_every_high_risk_resource() {
        let graph = DependencyGraph::new(vec![
            resource_with_type(
                "aws_iam_policy.shared",
                "aws_iam_policy",
                Action::Update,
                &[],
            ),
            resource_with_type(
                "aws_db_instance.orders",
                "aws_db_instance",
                Action::Replace,
                &[],
            ),
            resource_with_action("aws_instance.worker", Action::Update),
            resource_with_dependencies(
                "aws_instance.db_client_a",
                Action::NoOp,
                &["aws_db_instance.orders"],
            ),
            resource_with_dependencies(
                "aws_instance.db_client_b",
                Action::NoOp,
                &["aws_db_instance.orders"],
            ),
        ]);
        let app = App::new(graph, "test.json");

        let entries = app.high_risk_report_entries();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].address, "aws_db_instance.orders");
        assert_eq!(entries[0].score, 5);
        assert_eq!(entries[0].downstream_count, 2);
        assert!(entries[0]
            .reasons
            .contains(&"critical resource type".to_owned()));
        assert!(entries[0]
            .reasons
            .contains(&"replacement action".to_owned()));
        assert_eq!(entries[1].address, "aws_iam_policy.shared");
        assert!(entries[1].reasons.contains(&"IAM policy change".to_owned()));
        assert_eq!(entries[1].downstream_count, 0);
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
    fn topology_view_recenters_on_connected_nodes_and_tracks_back_forward_history() {
        let graph = DependencyGraph::new(vec![
            resource_with_dependencies("aws_vpc.root", Action::NoOp, &[]),
            resource_with_dependencies("aws_subnet.middle", Action::NoOp, &["aws_vpc.root"]),
            resource_with_dependencies("aws_instance.leaf", Action::NoOp, &["aws_subnet.middle"]),
        ]);
        let mut app = App::new(graph, "plan.json");

        app.toggle_topology_view();

        assert!(app.topology_view_enabled());
        assert_eq!(app.focused_pane, FocusPane::Topology);
        assert_eq!(
            app.topology_entries
                .iter()
                .map(|entry| entry.address.as_str())
                .collect::<Vec<_>>(),
            ["aws_vpc.root", "aws_subnet.middle", "aws_instance.leaf"]
        );
        assert_eq!(app.topology_selected_address(), Some("aws_vpc.root"));

        app.select_topology_next();
        assert_eq!(app.topology_selected_address(), Some("aws_subnet.middle"));
        app.recenter_on_topology_selection();
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_subnet.middle"
        );
        assert!(app.history_back());
        assert_eq!(app.selected_resource().unwrap().address, "aws_vpc.root");
        assert!(app.history_forward());
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_subnet.middle"
        );

        app.toggle_topology_view();
        assert!(!app.topology_view_enabled());
        assert_eq!(app.focused_pane, FocusPane::Resources);
    }

    #[test]
    fn topology_navigation_and_history_are_safe_for_empty_graphs() {
        let mut app = App::new(DependencyGraph::default(), "empty");

        app.toggle_topology_view();
        app.select_topology_next();
        app.select_topology_previous();
        app.recenter_on_topology_selection();

        assert!(!app.history_back());
        assert!(!app.history_forward());
        assert!(app.topology_selected_address().is_none());
    }

    #[test]
    fn inspection_history_is_bounded_and_new_navigation_discards_forward_entries() {
        let resources = (0..60)
            .map(|index| resource(&format!("aws_instance.node_{index:02}")))
            .collect();
        let mut app = App::new(DependencyGraph::new(resources), "plan.json");

        for _ in 1..60 {
            app.select_next();
        }
        assert_eq!(app.inspection_history.len(), 50);

        assert!(app.history_back());
        app.select_next();
        assert!(!app.history_forward());
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_instance.node_59"
        );
    }

    #[test]
    fn history_navigation_restores_filtered_resources_without_losing_forward_entries() {
        let graph = DependencyGraph::new(vec![
            resource("aws_instance.alpha"),
            resource("aws_instance.beta"),
            resource("aws_instance.gamma"),
        ]);
        let mut app = App::new(graph, "plan.json");
        app.select_next();
        app.select_next();
        app.begin_search();
        for character in "gamma".chars() {
            app.append_search_char(character);
        }
        app.finish_search();

        assert!(app.history_back());
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_instance.beta"
        );
        assert!(app.history_forward());
        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_instance.gamma"
        );
    }

    #[test]
    fn command_palette_fuzzy_filters_and_executes_selected_action() {
        let graph = DependencyGraph::new(vec![resource("aws_instance.web")]);
        let mut app = App::new(graph, "plan.json");
        app.simulated_taints.insert("aws_instance.web".to_owned());

        app.begin_palette();
        for character in "clear taints".chars() {
            app.append_palette_char(character);
        }

        assert_eq!(
            app.palette_matches().next().map(|command| command.name),
            Some("Clear simulated taints")
        );
        app.execute_palette_command().unwrap();

        assert!(app.simulated_taints.is_empty());
        assert!(!app.command_palette_active());
    }

    #[test]
    fn cancelling_command_palette_has_no_side_effects_and_empty_query_shows_all() {
        let graph = DependencyGraph::new(vec![resource("module.app.aws_instance.web")]);
        let mut app = App::new(graph, "plan.json");
        app.begin_palette();

        assert_eq!(app.palette_matches().count(), 9);
        app.append_palette_char('c');
        app.cancel_palette();

        assert!(!app.command_palette_active());
        assert!(app.palette_query().is_empty());
        assert!(!app.group_by_module);
        assert!(app.collapsed_modules.is_empty());
    }

    #[test]
    fn command_palette_applies_sort_and_module_commands() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_instance.normal", Action::Update),
            resource_with_type(
                "module.app.aws_instance.web",
                "aws_instance",
                Action::Create,
                &[],
            ),
        ]);
        let mut app = App::new(graph, "plan.json");

        app.begin_palette();
        for character in "sort risk".chars() {
            app.append_palette_char(character);
        }
        assert_eq!(
            app.palette_matches().next().map(|command| command.name),
            Some("Sort by risk")
        );
        app.execute_palette_command().unwrap();
        assert!(app.risk_sort_enabled());

        app.begin_palette();
        for character in "collapse all".chars() {
            app.append_palette_char(character);
        }
        assert_eq!(
            app.palette_matches().next().map(|command| command.name),
            Some("Collapse all modules")
        );
        app.execute_palette_command().unwrap();
        assert!(app.collapsed_modules.contains("module.app"));
    }

    #[test]
    fn help_visibility_toggles_without_changing_selection_or_filters() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("first", Action::Create),
            resource("second"),
        ]);
        let mut app = App::new(graph, "test.json");
        app.toggle_action_filter(0);

        assert!(!app.help_visible());
        app.toggle_help();

        assert!(app.help_visible());
        assert_eq!(app.selected_resource().unwrap().address, "first");
        assert_eq!(app.visible_addresses, ["first"]);

        app.toggle_help();
        assert!(!app.help_visible());
        assert_eq!(app.visible_addresses, ["first"]);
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
        assert!(app.footer_text().contains("r: sort risk"));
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
        assert_eq!(app.visible_addresses, ["module.app.service".to_owned()]);
        assert_eq!(
            app.selected_resource().unwrap().address,
            "module.app.service"
        );

        app.cancel_search();
        assert!(!app.search_active);
        assert!(app.search_query.is_empty());
        assert_eq!(app.visible_addresses.len(), 2);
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
        assert_eq!(app.visible_addresses, ["create".to_owned()]);
        assert_eq!(app.selected_resource().unwrap().address, "create");
        app.toggle_action_filter(2);
        assert_eq!(
            app.visible_addresses,
            ["create".to_owned(), "delete".to_owned()]
        );
        assert!(app.resources_title().contains("[filter: +,-]"));
        app.reset_action_filters();
        assert_eq!(app.visible_addresses.len(), 5);
    }

    #[test]
    fn no_matches_leave_selection_empty_and_navigation_safe() {
        let graph = DependencyGraph::new(vec![resource("one"), resource("two")]);
        let mut app = App::new(graph, "test.json");

        app.begin_search();
        for character in "missing".chars() {
            app.append_search_char(character);
        }
        assert!(app.visible_addresses.is_empty());
        assert!(app.selected_resource().is_none());
        app.select_next();
        app.select_previous();
        assert!(app.list_state.selected().is_none());
    }

    #[test]
    fn module_grouping_adds_root_and_action_count_headers() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_s3_bucket.logs", Action::Create),
            resource_with_type(
                "module.observability.helm_release.metrics",
                "helm_release",
                Action::Update,
                &[],
            ),
            resource_with_type(
                "module.observability.aws_instance.agent",
                "aws_instance",
                Action::Create,
                &[],
            ),
        ]);
        let mut app = App::new(graph, "plan.json");

        app.toggle_module_grouping();

        assert!(matches!(
            app.visible_rows().first(),
            Some(ResourceListRow::ModuleHeader {
                module,
                collapsed: false,
                action_summary,
            }) if module == "root" && action_summary == "+1"
        ));
        assert!(app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::ModuleHeader {
                module,
                collapsed: false,
                action_summary,
            } if module == "module.observability" && action_summary == "+1 ~1"
        )));
        assert!(app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::Resource {
                address,
                indented: true
            } if address == "module.observability.helm_release.metrics"
        )));
    }

    #[test]
    fn module_headers_toggle_collapse_and_expand_children() {
        let graph = DependencyGraph::new(vec![
            resource_with_type(
                "module.observability.helm_release.metrics",
                "helm_release",
                Action::Update,
                &[],
            ),
            resource_with_type(
                "module.observability.aws_instance.agent",
                "aws_instance",
                Action::Create,
                &[],
            ),
        ]);
        let mut app = App::new(graph, "plan.json");
        app.toggle_module_grouping();
        app.selected = app
            .visible_rows()
            .iter()
            .position(|row| {
                matches!(
                    row,
                    ResourceListRow::ModuleHeader { module, .. } if module == "module.observability"
                )
            })
            .unwrap();
        app.sync_selection();

        app.toggle_selected_module();
        assert!(matches!(
            app.visible_rows().get(app.list_state.selected().unwrap()),
            Some(ResourceListRow::ModuleHeader {
                module,
                collapsed: true,
                ..
            }) if module == "module.observability"
        ));
        assert!(!app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::Resource { address, .. }
                if address.starts_with("module.observability.")
        )));

        app.toggle_selected_module();
        assert!(app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::Resource {
                address,
                indented: true
            } if address == "module.observability.helm_release.metrics"
        )));
    }

    #[test]
    fn search_and_action_filters_expand_matching_collapsed_modules() {
        let graph = DependencyGraph::new(vec![
            resource_with_type(
                "module.observability.helm_release.metrics",
                "helm_release",
                Action::Update,
                &[],
            ),
            resource_with_type(
                "module.network.google_compute_network.main",
                "google_compute_network",
                Action::Create,
                &[],
            ),
        ]);
        let mut app = App::new(graph, "plan.json");
        app.toggle_module_grouping();
        app.collapse_all_modules();
        assert!(!app
            .visible_rows()
            .iter()
            .any(|row| matches!(row, ResourceListRow::Resource { .. })));

        app.begin_search();
        for character in "metrics".chars() {
            app.append_search_char(character);
        }
        assert!(app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::Resource { address, .. }
                if address == "module.observability.helm_release.metrics"
        )));

        app.cancel_search();
        assert!(!app
            .visible_rows()
            .iter()
            .any(|row| matches!(row, ResourceListRow::Resource { .. })));
        app.toggle_action_filter(0);
        assert!(app.visible_rows().iter().any(|row| matches!(
            row,
            ResourceListRow::Resource { address, .. }
                if address == "module.network.google_compute_network.main"
        )));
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

    #[test]
    fn reload_preserves_selection_filters_search_and_simulated_taints() {
        let graph = DependencyGraph::new(vec![
            resource_with_action("aws_instance.app", Action::Update),
            resource_with_action("aws_instance.worker", Action::Update),
        ]);
        let mut app = App::new(graph, "plan.json");
        app.select_next();
        app.simulated_taints
            .insert("aws_instance.worker".to_owned());
        app.action_filters[1] = true;
        app.search_query = "worker".to_owned();

        let reloaded = DependencyGraph::new(vec![
            resource_with_action("aws_instance.app", Action::Update),
            resource_with_action("aws_instance.worker", Action::Update),
            resource_with_action("aws_instance.new", Action::Update),
        ]);
        app.reload_graph(reloaded);

        assert_eq!(
            app.selected_resource().unwrap().address,
            "aws_instance.worker"
        );
        assert_eq!(app.search_query, "worker");
        assert_eq!(app.action_filters, [false, true, false, false]);
        assert!(app.simulated_taints.contains("aws_instance.worker"));
        assert_eq!(app.visible_addresses, ["aws_instance.worker".to_owned()]);
    }

    #[test]
    fn watch_header_shows_reload_time_and_clears_transient_warning() {
        let mut app = App::new(DependencyGraph::default(), "plan.json");
        app.enable_watching();
        assert!(app
            .summary_header()
            .contains("WATCHING • waiting for changes"));

        app.set_watch_warning("Reload skipped".to_owned());
        assert!(app.summary_header().contains("WARNING: Reload skipped"));

        app.record_reload();
        assert!(app.summary_header().contains("WATCHING • reloaded "));
        assert!(!app.summary_header().contains("WARNING:"));
    }
}
