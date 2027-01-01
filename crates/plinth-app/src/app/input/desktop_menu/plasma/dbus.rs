//! `DBusMenu` v3. The panel asks for a layout on activation and before opening
//! a submenu. No menu state is rebuilt during typing or painting.
use super::{Event, Item, MenuCommand, Message, ShellEvent, WindowProxy};
use std::{collections::HashMap, sync::mpsc, time::Duration};
use zbus::{fdo, zvariant::Value};

type Props = HashMap<String, Value<'static>>;
type Layout = (i32, Props, Vec<Value<'static>>);
type MenuEvent<'a> = (i32, String, Value<'a>, u32);

struct Node {
    id: i32,
    props: Props,
    children: Vec<i32>,
    command: Option<MenuCommand>,
}

impl Node {
    fn properties(&self, names: &[String]) -> Props {
        self.props
            .iter()
            .filter(|(name, _)| names.is_empty() || names.contains(name))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }
}

#[derive(Default)]
struct Tree {
    revision: u32,
    last_id: i32,
    root: Option<Item>,
    nodes: Vec<Node>,
}

impl Tree {
    fn refresh(&mut self, items: Vec<Item>) {
        let root = Item::Submenu(String::new(), items);
        if self.root.as_ref() == Some(&root) {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        let old = self.nodes.drain(..).map(|n| (n.id, n)).collect();
        self.add(&root, &old, Some(0));
        self.root = Some(root);
    }

    fn add(&mut self, item: &Item, old: &HashMap<i32, Node>, previous: Option<i32>) -> i32 {
        let mut props = Props::new();
        let mut command = None;
        let mut children = &[][..];
        let label = match item {
            Item::Separator => {
                props.insert("type".into(), Value::from("separator"));
                None
            }
            Item::Submenu(title, entries) => {
                props.insert("children-display".into(), Value::from("submenu"));
                children = entries;
                Some(title)
            }
            Item::Action {
                command: action,
                label,
                enabled,
                checked,
                shortcut,
            } => {
                command = Some(*action);
                props.insert("enabled".into(), Value::from(*enabled));
                if let Some(on) = checked {
                    props.insert("toggle-type".into(), Value::from("checkmark"));
                    props.insert("toggle-state".into(), Value::from(i32::from(*on)));
                }
                if let Some(keys) = shortcut {
                    props.insert("shortcut".into(), Value::from(vec![keys.clone()]));
                }
                Some(label)
            }
        };
        if let Some(label) = label {
            props.insert("label".into(), Value::from(label.replace('_', "__")));
        }
        // A cached id must never start executing a different command when
        // conditional items appear or disappear.
        let index = self.nodes.len();
        // Match by position within the parent. Adding a File action must
        // not invalidate the panel's saved id for the Edit submenu.
        let prior = previous.and_then(|id| old.get(&id)).filter(|p| {
            p.command == command && p.props.get("children-display") == props.get("children-display")
        });
        let id = if index == 0 {
            0
        } else if let Some(prev) = prior {
            prev.id
        } else {
            self.last_id += 1;
            self.last_id
        };
        self.nodes.push(Node {
            id,
            props,
            children: Vec::new(),
            command,
        });
        self.nodes[index].children = children
            .iter()
            .enumerate()
            .map(|(slot, child)| {
                let previous = prior.and_then(|node| node.children.get(slot)).copied();
                self.add(child, old, previous)
            })
            .collect();
        id
    }

    fn node(&self, id: i32) -> fdo::Result<&Node> {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| fdo::Error::InvalidArgs("Unknown menu item".into()))
    }

    fn layout(&self, id: i32, depth: i32, names: &[String]) -> fdo::Result<Layout> {
        let node = self.node(id)?;
        let mut children = Vec::new();
        if depth != 0 {
            for &child in &node.children {
                children.push(Value::from(self.layout(
                    child,
                    depth.saturating_sub(1),
                    names,
                )?));
            }
        }
        Ok((id, node.properties(names), children))
    }
}

pub(super) struct Menu {
    proxy: WindowProxy,
    tree: Tree,
}

impl Menu {
    pub(super) fn new(proxy: WindowProxy) -> Self {
        Self {
            proxy,
            tree: Tree::default(),
        }
    }

    fn send(&self, msg: Message) -> fdo::Result<()> {
        self.proxy
            .send_event(ShellEvent::PlasmaMenu(Event(msg)).into())
            .map_err(|_| fdo::Error::Failed("Window closed".into()))
    }

    fn read(&mut self) -> fdo::Result<()> {
        let (tx, rx) = mpsc::channel();
        self.send(Message::Read(tx))?;
        // Only the bus worker waits. Never hold the UI loop while serving a request.
        let items = rx
            .recv_timeout(Duration::from_millis(500))
            .map_err(|_| fdo::Error::Failed("Window unavailable".into()))?;
        self.tree.refresh(items);
        Ok(())
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &mut self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        self.read()?;
        Ok((
            self.tree.revision,
            self.tree
                .layout(parent_id, recursion_depth, &property_names)?,
        ))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, Props)> {
        self.tree
            .nodes
            .iter()
            .filter(|n| ids.is_empty() || ids.contains(&n.id))
            .map(|n| (n.id, n.properties(&property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<Value<'static>> {
        self.tree
            .node(id)?
            .props
            .get(&name)
            .cloned()
            .ok_or(fdo::Error::UnknownProperty(name))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) -> fdo::Result<()> {
        if event_id == "clicked" {
            let node = self.tree.node(id)?;
            if let Some(command) = node.command
                && node.props.get("enabled") == Some(&Value::from(true))
            {
                self.send(Message::Click(command))?;
            }
        }
        Ok(())
    }

    fn event_group(&self, events: Vec<MenuEvent<'_>>) -> Vec<i32> {
        events
            .into_iter()
            .filter_map(|(id, event, data, time)| {
                self.event(id, &event, data, time).is_err().then_some(id)
            })
            .collect()
    }

    // Each submenu may have been cached at a different revision. Have the
    // importer request that branch again, even if another branch was just read.
    fn about_to_show(&self, id: i32) -> fdo::Result<bool> {
        self.tree.node(id)?;
        Ok(true)
    }

    #[zbus(out_args("updatesNeeded", "idErrors"))]
    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        ids.into_iter().partition(|id| self.tree.node(*id).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Action;
    use zbus::zvariant::Type;

    #[test]
    fn plasma_layout_filters_properties_and_never_retargets_an_old_click() {
        let mut tree = Tree::default();
        let action = |action| Item::Action {
            label: "An_item".to_string(),
            enabled: true,
            checked: Some(false),
            shortcut: Some(vec!["Control".into(), "S".into()]),
            command: MenuCommand::DesktopAction(action),
        };
        let menu = |items| {
            vec![
                Item::Submenu("File".into(), items),
                Item::Submenu("Edit".into(), vec![]),
            ]
        };
        tree.refresh(menu(vec![action(Action::Save), action(Action::Quit)]));
        let layout = tree.layout(0, 1, &[]).unwrap();
        assert_eq!(Layout::SIGNATURE.to_string(), "(ia{sv}av)");
        assert_eq!(layout.2.len(), 2);
        let edit = tree.node(0).unwrap().children[1];
        let file = tree.node(0).unwrap().children[0];
        let save = tree.node(file).unwrap().children[0];
        assert_eq!(
            tree.node(save).unwrap().props["toggle-state"],
            Value::from(0i32)
        );
        let (_, props, children) = tree.layout(save, 0, &["label".into()]).unwrap();
        assert_eq!(props.len(), 1);
        assert_eq!(props["label"], Value::from("An__item"));
        assert!(children.is_empty());
        assert_eq!(
            tree.node(save).unwrap().props["shortcut"]
                .value_signature()
                .to_string(),
            "aas"
        );
        tree.refresh(menu(vec![action(Action::Quit)]));
        assert!(tree.node(save).is_err());
        assert_eq!(tree.node(0).unwrap().children[1], edit);
        assert_eq!(tree.node(file).unwrap().children.len(), 1);
    }
}
