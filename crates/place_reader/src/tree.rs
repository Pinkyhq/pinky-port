use crate::{
    Error,
    input::{Context, Map, add, at, at_mut},
    types::{Ref, Value},
};

#[derive(Debug, PartialEq)]
pub struct Instance {
    pub referent: Ref,
    pub class: String,
    pub name: String,
    pub parent: Option<Ref>,
    pub children: Vec<Ref>,
    pub properties: Map<String, Value>,
}

#[derive(Debug, PartialEq)]
pub enum Warning {
    DecimalBytes,
    EmbeddedContent {
        object: Ref,
        property: String,
    },
    SkippedColumn {
        class: String,
        property: String,
        ty: u8,
    },
}

#[derive(Debug, PartialEq)]
pub struct Tree {
    pub warnings: Vec<Warning>,
    /// Index zero is the synthetic DataModel root; subsequent IDs follow file order.
    pub instances: Vec<Instance>,
    pub metadata: Map<String, String>,
}

impl Tree {
    pub fn get(&self, referent: Ref) -> Option<&Instance> {
        self.instances.get(referent)
    }
    pub(crate) fn new(cx: &mut Context<'_>) -> Result<Self, Error> {
        let mut tree = Self {
            warnings: Vec::new(),
            instances: Vec::new(),
            metadata: Map::default(),
        };
        tree.add("DataModel", cx)?;
        Ok(tree)
    }
    pub(crate) fn add(&mut self, class: &str, cx: &mut Context<'_>) -> Result<Ref, Error> {
        let id = self.instances.len();
        if id > cx.limits.max_instances {
            return Err(Error("instance limit exceeded"));
        }
        let instance = Instance {
            referent: id,
            class: cx.string(class)?,
            name: cx.string(class)?,
            parent: None,
            children: Vec::new(),
            properties: Map::default(),
        };
        cx.push(&mut self.instances, instance)?;
        Ok(id)
    }
    pub(crate) fn link(
        &mut self,
        child: Ref,
        parent: Ref,
        cx: &mut Context<'_>,
    ) -> Result<(), Error> {
        if parent >= self.instances.len() {
            return Err(Error("unknown parent"));
        }
        if child == 0 {
            return Err(Error("invalid child"));
        }
        let instance = self
            .instances
            .get_mut(child)
            .ok_or(Error("unknown child"))?;
        if let Some(previous) = instance.parent {
            return Err(Error(if previous == 0 && parent == 0 {
                "root listed twice"
            } else {
                "child listed under two parents"
            }));
        }
        instance.parent = Some(parent);
        cx.push(&mut at_mut(&mut self.instances, parent)?.children, child)
    }
    pub(crate) fn finish(&mut self, cx: &mut Context<'_>) -> Result<(), Error> {
        let mut queue = Vec::new();
        cx.push(&mut queue, (0usize, 0usize, 0usize))?;
        let mut cursor = 0;
        while let Some(&(id, _, depth)) = queue.get(cursor) {
            if depth > cx.limits.max_depth {
                return Err(Error("nesting depth limit exceeded"));
            }
            for &child in &at(&self.instances, id)?.children {
                cx.push(&mut queue, (child, id, add(depth, 1)?))?;
            }
            cursor = add(cursor, 1)?;
        }
        if self.instances.iter().skip(1).any(|i| i.parent.is_none()) {
            return Err(Error("instance has no parent link"));
        }
        if queue.len() != self.instances.len() {
            return Err(Error("parent cycle"));
        }
        // Install validated links by queue, retaining the reading-order IDs.
        for instance in &mut self.instances {
            instance.parent = None;
            instance.children.clear();
        }
        for (child, parent, _) in queue.into_iter().skip(1) {
            self.link(child, parent, cx)?;
        }
        Ok(())
    }
}
