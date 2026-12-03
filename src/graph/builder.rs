use crate::parser::ResourceNode;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::Bfs;
use std::collections::{HashMap, HashSet};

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

    /// Returns the selected resource and all transitive dependents it can affect.
    ///
    /// An unrecognized address produces an empty result. Returned resources are sorted by address.
    pub fn blast_radius(&self, address: &str) -> Vec<&ResourceNode> {
        let Some(&start) = self.address_to_index.get(address) else {
            return Vec::new();
        };

        let mut bfs = Bfs::new(&self.graph, start);
        let mut affected = Vec::new();
        while let Some(index) = bfs.next(&self.graph) {
            affected.push(&self.graph[index]);
        }
        affected.sort_unstable_by(|left, right| left.address.cmp(&right.address));
        affected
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
            .map(|resource| resource.address.as_str())
            .collect();
        assert_eq!(
            affected,
            [
                "aws_db_instance.orders",
                "aws_subnet.private",
                "aws_vpc.main"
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
            .map(|resource| resource.address.as_str())
            .collect();
        assert_eq!(affected, ["aws_instance.app", "aws_subnet.private[0]"]);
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
}
