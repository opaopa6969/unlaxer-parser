//! Evaluation-time environments for typed ASTs: frames, shadowing and closures.
//! The parse-time [`ScopeMode`] only names the policy; the environment is created by evaluation and
//! shares no state with the parser, so a parse rollback cannot reach it.
use crate::ScopeMode;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// A frame and the frames around it. Cloning shares the frame: a closure observes bindings added
/// or assigned after it was created, and keeps its frames alive after the block has ended.
///
/// A frame which holds its own closure is a reference cycle; [`Environment::clear`] breaks it.
#[derive(Debug)]
pub struct Environment<V>(Rc<Frame<V>>);

#[derive(Debug)]
struct Frame<V> {
    names: RefCell<BTreeMap<String, V>>,
    parent: Option<Environment<V>>,
}

/// A name which no frame binds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unbound(pub String);

impl<V> Clone for Environment<V> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<V> Default for Environment<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> Environment<V> {
    pub fn new() -> Self {
        Self(Rc::new(Frame {
            names: RefCell::new(BTreeMap::new()),
            parent: None,
        }))
    }

    /// A new innermost frame.
    pub fn child(&self) -> Self {
        Self(Rc::new(Frame {
            names: RefCell::new(BTreeMap::new()),
            parent: Some(self.clone()),
        }))
    }

    pub fn parent(&self) -> Option<&Self> {
        self.0.parent.as_ref()
    }

    /// Binds in this frame: it shadows outer frames and replaces this frame's earlier binding.
    pub fn define(&self, name: impl Into<String>, value: V) {
        self.0.names.borrow_mut().insert(name.into(), value);
    }

    /// Replaces the innermost binding of a name.
    pub fn assign(&self, name: &str, value: V) -> Result<(), Unbound> {
        let mut frame = Some(self);
        while let Some(environment) = frame {
            if let Some(slot) = environment.0.names.borrow_mut().get_mut(name) {
                *slot = value;
                return Ok(());
            }
            frame = environment.parent();
        }
        Err(Unbound(name.to_owned()))
    }

    /// Drops this frame's bindings, including the closures which keep it alive.
    pub fn clear(&self) {
        // Values may drop environments which borrow this frame, so release the borrow first.
        let dropped = std::mem::take(&mut *self.0.names.borrow_mut());
        drop(dropped);
    }

    pub fn same_frame(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Captures this environment as the definition environment of `code`.
    pub fn close<C>(&self, mode: ScopeMode, code: C) -> Closure<V, C> {
        Closure {
            mode,
            environment: self.clone(),
            code,
        }
    }
}

impl<V: Clone> Environment<V> {
    /// The innermost binding of a name.
    pub fn get(&self, name: &str) -> Result<V, Unbound> {
        let mut frame = Some(self);
        while let Some(environment) = frame {
            if let Some(value) = environment.0.names.borrow().get(name) {
                return Ok(value.clone());
            }
            frame = environment.parent();
        }
        Err(Unbound(name.to_owned()))
    }

    /// Every visible binding ordered by name; inner frames shadow outer ones.
    pub fn bindings(&self) -> Vec<(String, V)> {
        let mut found = BTreeMap::new();
        let mut frame = Some(self);
        while let Some(environment) = frame {
            for (name, value) in environment.0.names.borrow().iter() {
                found.entry(name.clone()).or_insert_with(|| value.clone());
            }
            frame = environment.parent();
        }
        found.into_iter().collect()
    }
}

/// Code with the environment it was defined in.
#[derive(Debug)]
pub struct Closure<V, C> {
    pub mode: ScopeMode,
    pub environment: Environment<V>,
    pub code: C,
}

impl<V, C: Clone> Clone for Closure<V, C> {
    fn clone(&self) -> Self {
        Self {
            mode: self.mode,
            environment: self.environment.clone(),
            code: self.code.clone(),
        }
    }
}

impl<V, C> Closure<V, C> {
    /// The frame of one call: inside the definition environment for lexical scope, inside the
    /// caller's for dynamic scope.
    pub fn frame(&self, caller: &Environment<V>) -> Environment<V> {
        match self.mode {
            ScopeMode::Lexical => self.environment.child(),
            ScopeMode::Dynamic => caller.child(),
        }
    }
}
