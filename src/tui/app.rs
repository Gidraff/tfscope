use crate::graph::DependencyGraph;
use crate::parser::ResourceNode;
use ratatui::widgets::ListState;

pub struct App {
    pub graph: DependencyGraph,
    addresses: Vec<String>,
    selected: usize,
    pub list_state: ListState,
}

impl App {
    pub fn new(graph: DependencyGraph) -> Self {
        let addresses = graph
            .resources()
            .map(|resource| resource.address.clone())
            .collect::<Vec<_>>();
        let mut list_state = ListState::default();
        list_state.select((!addresses.is_empty()).then_some(0));
        Self {
            graph,
            addresses,
            selected: 0,
            list_state,
        }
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

    fn sync_selection(&mut self) {
        self.list_state
            .select((!self.addresses.is_empty()).then_some(self.selected));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{Action, ResourceNode};
    use serde_json::Value;

    fn resource(address: &str) -> ResourceNode {
        ResourceNode {
            address: address.to_owned(),
            resource_type: "test_resource".to_owned(),
            name: address.to_owned(),
            provider: "test".to_owned(),
            action: Action::NoOp,
            before: Value::Null,
            after: Value::Null,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: Vec::new(),
        }
    }

    #[test]
    fn selection_moves_and_stays_within_resource_bounds() {
        let graph = DependencyGraph::new(vec![resource("first"), resource("second")]);
        let mut app = App::new(graph);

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
        let mut app = App::new(DependencyGraph::default());
        app.select_next();
        app.select_previous();
        app.select_last();
        assert!(app.selected_resource().is_none());
    }
}
