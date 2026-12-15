use crate::parser::ResourceNode;
use petgraph::{
    graph::{DiGraph, NodeIndex},
    Direction,
};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SimulationResult {
    pub root_taints: HashSet<String>,
    pub cascaded: HashSet<String>,
}

impl SimulationResult {
    pub fn affected_count(&self) -> usize {
        self.root_taints.len() + self.cascaded.len()
    }
}

/// A Terraform dependency graph with edges directed from dependencies to dependents.
#[derive(Debug, Default)]
pub struct DependencyGraph {
    graph: DiGraph<ResourceNode, ()>,
    address_to_index: HashMap<String, NodeIndex>,
}

impl DependencyGraph {
    /// Builds a graph from parsed resources. Dependencies without a matching resource are ignored.
    pub fn new(resources: Vec<ResourceNode>) -> Self {
        let mut graph = DiGraph::new();
        let mut address_to_index = HashMap::new();
        let mut addresses_by_base: HashMap<String, Vec<NodeIndex>> = HashMap::new();

        for resource in resources {
            let address = resource.address.clone();
            let index = graph.add_node(resource);
            address_to_index.insert(address.clone(), index);
            addresses_by_base
                .entry(base_address(&address).to_owned())
                .or_default()
                .push(index);
        }

        let mut edge_set = HashSet::new();
        let mut edges = Vec::new();
        for dependent in graph.node_indices() {
            let dependencies = &graph[dependent].depends_on;
            for dependency in dependencies {
                let resolved = address_to_index
                    .get(dependency)
                    .copied()
                    .map(|index| vec![index])
                    .or_else(|| {
                        if dependency.contains('[') {
                            None
                        } else {
                            addresses_by_base.get(base_address(dependency)).cloned()
                        }
                    });

                if let Some(dependency_indices) = resolved {
                    for dependency_index in dependency_indices {
                        if edge_set.insert((dependency_index, dependent)) {
                            edges.push((dependency_index, dependent));
                        }
                    }
                }
            }
        }
        for (dependency, dependent) in edges {
            graph.add_edge(dependency, dependent, ());
        }

        Self {
            graph,
            address_to_index,
        }
    }

    /// Returns the underlying graph for traversal and rendering.
    pub fn graph(&self) -> &DiGraph<ResourceNode, ()> {
        &self.graph
    }

    /// Looks up a resource by its full Terraform address.
    pub fn resource(&self, address: &str) -> Option<&ResourceNode> {
        self.address_to_index
            .get(address)
            .map(|&index| &self.graph[index])
    }

    /// Iterates over resources in graph insertion order.
    pub fn resources(&self) -> impl Iterator<Item = &ResourceNode> {
        self.graph.node_weights()
    }

    /// Returns the selected resource at depth zero and downstream dependents by BFS depth.
    pub fn blast_radius(&self, address: &str) -> Vec<(usize, &ResourceNode)> {
        self.traverse(address, Direction::Outgoing)
    }

    /// Returns a risk score based on the change, resource type, security exposure, and dependents.
    pub fn risk_score(&self, address: &str) -> u8 {
        let Some(resource) = self.resource(address) else {
            return 0;
        };
        let downstream_count = if self.has_three_or_more_downstream(address) {
            3
        } else {
            0
        };
        super::risk::score_resource(resource, downstream_count)
    }

    /// Returns the score and explainable factors for a resource's change.
    pub(crate) fn risk_assessment(&self, address: &str) -> Option<super::RiskAssessment> {
        let resource = self.resource(address)?;
        let downstream_count = self.blast_radius(address).len().saturating_sub(1);
        Some(super::risk::assess_resource(resource, downstream_count))
    }

    /// Simulates replacements for tainted roots and all transitively dependent resources.
    pub fn simulate_taints(&self, tainted: &HashSet<String>) -> SimulationResult {
        let root_taints: HashSet<_> = tainted
            .iter()
            .filter(|address| self.address_to_index.contains_key(*address))
            .cloned()
            .collect();
        let mut cascaded = HashSet::new();

        for root in &root_taints {
            for (depth, resource) in self.blast_radius(root) {
                if depth > 0 {
                    cascaded.insert(resource.address.clone());
                }
            }
        }
        cascaded.retain(|address| !root_taints.contains(address));

        SimulationResult {
            root_taints,
            cascaded,
        }
    }

    /// Returns transitive dependencies in BFS order, excluding the selected resource.
    pub fn upstream_dependencies_with_depth(&self, address: &str) -> Vec<(usize, &ResourceNode)> {
        self.traverse(address, Direction::Incoming)
            .into_iter()
            .skip(1)
            .collect()
    }

    fn traverse(&self, address: &str, direction: Direction) -> Vec<(usize, &ResourceNode)> {
        let Some(&start) = self.address_to_index.get(address) else {
            return Vec::new();
        };

        let mut queue = VecDeque::from([(start, 0)]);
        let mut visited = HashSet::from([start]);
        let mut traversal = Vec::new();

        while let Some((index, depth)) = queue.pop_front() {
            traversal.push((depth, &self.graph[index]));
            let mut neighbors: Vec<_> = self.graph.neighbors_directed(index, direction).collect();
            neighbors.sort_unstable_by(|left, right| {
                self.graph[*left].address.cmp(&self.graph[*right].address)
            });
            for neighbor in neighbors {
                if visited.insert(neighbor) {
                    queue.push_back((neighbor, depth + 1));
                }
            }
        }
        traversal
    }

    fn has_three_or_more_downstream(&self, address: &str) -> bool {
        let Some(&start) = self.address_to_index.get(address) else {
            return false;
        };

        let mut queue = VecDeque::from([start]);
        let mut visited = HashSet::from([start]);
        let mut downstream_count = 0;
        while let Some(index) = queue.pop_front() {
            for dependent in self.graph.neighbors_directed(index, Direction::Outgoing) {
                if visited.insert(dependent) {
                    downstream_count += 1;
                    if downstream_count >= 3 {
                        return true;
                    }
                    queue.push_back(dependent);
                }
            }
        }
        false
    }
}

fn base_address(address: &str) -> &str {
    address.split_once('[').map_or(address, |(base, _)| base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Action;
    use serde_json::Value;

    fn resource(address: &str, depends_on: &[&str]) -> ResourceNode {
        let (resource_type, name) = address
            .split_once('.')
            .map(|(resource_type, name)| (resource_type.to_owned(), name.to_owned()))
            .unwrap_or_else(|| ("test_resource".to_owned(), address.to_owned()));

        ResourceNode {
            address: address.to_owned(),
            resource_type,
            name,
            provider: "test".to_owned(),
            action: Action::NoOp,
            before: Value::Null,
            after: Value::Null,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: depends_on
                .iter()
                .map(|dependency| (*dependency).to_owned())
                .collect(),
            drifted: false,
        }
    }

    #[test]
    fn blast_radius_includes_transitive_dependents_only() {
        let graph = DependencyGraph::new(vec![
            resource("aws_vpc.main", &[]),
            resource("aws_subnet.private", &["aws_vpc.main"]),
            resource("aws_db_instance.orders", &["aws_subnet.private"]),
            resource("aws_s3_bucket.logs", &[]),
        ]);

        let affected: Vec<_> = graph
            .blast_radius("aws_vpc.main")
            .into_iter()
            .map(|(_, resource)| resource.address.as_str())
            .collect();
        assert_eq!(
            affected,
            [
                "aws_vpc.main",
                "aws_subnet.private",
                "aws_db_instance.orders"
            ]
        );
    }

    #[test]
    fn base_address_dependency_resolves_all_indexed_instances() {
        let graph = DependencyGraph::new(vec![
            resource("aws_subnet.private[0]", &[]),
            resource("aws_subnet.private[1]", &[]),
            resource("aws_instance.app", &["aws_subnet.private"]),
        ]);

        assert_eq!(graph.graph().edge_count(), 2);
        let affected: Vec<_> = graph
            .blast_radius("aws_subnet.private[0]")
            .into_iter()
            .map(|(_, resource)| resource.address.as_str())
            .collect();
        assert_eq!(affected, ["aws_subnet.private[0]", "aws_instance.app"]);
    }

    #[test]
    fn missing_dependencies_do_not_create_phantom_resources() {
        let graph = DependencyGraph::new(vec![resource("aws_instance.app", &["aws_vpc.missing"])]);

        assert_eq!(graph.graph().node_count(), 1);
        assert_eq!(graph.graph().edge_count(), 0);
        assert!(graph.blast_radius("aws_vpc.missing").is_empty());
    }

    #[test]
    fn indexed_dependency_targets_only_the_matching_instance() {
        let graph = DependencyGraph::new(vec![
            resource("aws_subnet.private[0]", &[]),
            resource("aws_subnet.private[1]", &[]),
            resource("aws_instance.app", &["aws_subnet.private[1]"]),
        ]);

        assert_eq!(graph.graph().edge_count(), 1);
        assert_eq!(graph.blast_radius("aws_subnet.private[0]").len(), 1);
        assert_eq!(graph.blast_radius("aws_subnet.private[1]").len(), 2);
    }

    #[test]
    fn blast_radius_orders_resources_by_bfs_depth() {
        let graph = DependencyGraph::new(vec![
            resource("root", &[]),
            resource("branch.b", &["root"]),
            resource("branch.a", &["root"]),
            resource("leaf.z", &["branch.b"]),
            resource("leaf.a", &["branch.a"]),
        ]);

        let entries = graph.blast_radius("root");
        let entries: Vec<_> = entries
            .iter()
            .map(|(depth, resource)| (*depth, resource.address.as_str()))
            .collect();
        assert_eq!(
            entries,
            [
                (0, "root"),
                (1, "branch.a"),
                (1, "branch.b"),
                (2, "leaf.a"),
                (2, "leaf.z")
            ]
        );
    }

    #[test]
    fn upstream_dependencies_are_breadth_first_and_exclude_root() {
        let graph = DependencyGraph::new(vec![
            resource("root", &[]),
            resource("branch.b", &["root"]),
            resource("branch.a", &["root"]),
            resource("leaf", &["branch.b", "branch.a"]),
        ]);

        let entries = graph.upstream_dependencies_with_depth("leaf");
        let entries: Vec<_> = entries
            .iter()
            .map(|(depth, resource)| (*depth, resource.address.as_str()))
            .collect();
        assert_eq!(entries, [(1, "branch.a"), (1, "branch.b"), (2, "root")]);
    }

    #[test]
    fn simulated_taint_cascades_through_multiple_dependency_hops() {
        let graph = DependencyGraph::new(vec![
            resource("root", &[]),
            resource("middle", &["root"]),
            resource("leaf", &["middle"]),
            resource("unrelated", &[]),
        ]);
        let tainted = HashSet::from(["root".to_owned()]);

        let result = graph.simulate_taints(&tainted);

        assert_eq!(result.root_taints, HashSet::from(["root".to_owned()]));
        assert_eq!(
            result.cascaded,
            HashSet::from(["middle".to_owned(), "leaf".to_owned()])
        );
        assert_eq!(result.affected_count(), 3);
    }

    #[test]
    fn empty_simulated_taints_clear_all_results() {
        let graph = DependencyGraph::new(vec![
            resource("root", &[]),
            resource("dependent", &["root"]),
        ]);

        let result = graph.simulate_taints(&HashSet::new());

        assert!(result.root_taints.is_empty());
        assert!(result.cascaded.is_empty());
        assert_eq!(result.affected_count(), 0);
    }
}
