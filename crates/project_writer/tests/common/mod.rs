#![forbid(unsafe_code)]
use place_reader::{Tree, tree::Instance, types::Value};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
pub struct Temp(pub PathBuf);
impl Default for Temp {
    fn default() -> Self {
        let p = std::env::temp_dir().join(format!(
            "pinky-writer-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
pub fn tree() -> Tree {
    Tree {
        instances: vec![Instance {
            referent: 0,
            class: "DataModel".into(),
            name: "DataModel".into(),
            parent: None,
            children: Vec::new(),
            properties: Default::default(),
        }],
        warnings: Vec::new(),
        metadata: Default::default(),
    }
}
pub fn object(tree: &mut Tree, parent: usize, class: &str, name: &str) -> usize {
    let id = tree.instances.len();
    tree.instances.push(Instance {
        referent: id,
        class: class.into(),
        name: name.into(),
        parent: Some(parent),
        children: Vec::new(),
        properties: Default::default(),
    });
    tree.instances[parent].children.push(id);
    id
}
pub fn script(tree: &mut Tree, parent: usize, class: &str, name: &str, source: &str) -> usize {
    let id = object(tree, parent, class, name);
    tree.instances[id]
        .properties
        .insert("Source".into(), Value::String(source.into()));
    id
}
