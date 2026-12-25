use std::collections::HashMap;
use std::ops::Add;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::{VmError, Vm};

/// Thread-local monitor state for a Java object.
/// Interior mutability: wait() must not hold an outer lock while
/// blocked on the condvar, or notify() can never reach it.
#[derive(Debug)]
pub struct MonitorState {
    state: Mutex<(u32, u32)>, // (owner, reentrant count)
    condvar: Condvar,
}

impl Default for MonitorState {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitorState {
    pub fn new() -> Self {
        Self {
            state: Mutex::new((0, 0)),
            condvar: Condvar::new(),
        }
    }

    pub fn try_enter(&self, thread_id: u32) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.1 == 0 || state.0 == thread_id {
            state.0 = thread_id;
            state.1 += 1;
            true
        } else {
            false
        }
    }

    /// Take the monitor `count` times at once if free or ours.
    pub fn try_enter_n(&self, thread_id: u32, count: u32) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.1 == 0 || state.0 == thread_id {
            state.0 = thread_id;
            state.1 += count.max(1);
            true
        } else {
            false
        }
    }

    /// Take over the monitor whatever its owner (owner thread gone).
    pub fn force_enter(&self, thread_id: u32, count: u32) {
        let mut state = self.state.lock().unwrap();
        *state = (thread_id, count.max(1));
    }

    /// Release every hold of `thread_id` (Object.wait); returns the
    /// count to restore afterwards.
    pub fn release_all(&self, thread_id: u32) -> u32 {
        let mut state = self.state.lock().unwrap();
        if state.0 != thread_id || state.1 == 0 {
            return 1;
        }
        let n = state.1;
        *state = (0, 0);
        self.condvar.notify_all();
        n
    }

    pub fn enter(&self, thread_id: u32) {
        let mut state = self.state.lock().unwrap();
        loop {
            if state.1 == 0 || state.0 == thread_id {
                break;
            }
            state = self.condvar.wait(state).unwrap();
        }
        state.0 = thread_id;
        state.1 += 1;
    }

    pub fn exit(&self, thread_id: u32) -> Result<bool, VmError> {
        let mut state = self.state.lock().unwrap();
        if state.1 == 0 || state.0 != thread_id {
            return Err(VmError::IllegalMonitorState);
        }
        state.1 -= 1;
        let released = state.1 == 0;
        if released {
            state.0 = 0;
            self.condvar.notify_all();
        }
        Ok(released)
    }

    pub fn wait(
        &self,
        thread_id: u32,
        timeout_ms: Option<u64>,
        timeout_ns: Option<u64>,
    ) -> Result<bool, VmError> {
        let mut state = self.state.lock().unwrap();
        if state.1 != 0 && state.0 != thread_id {
            return Err(VmError::IllegalMonitorState);
        }
        let count = state.1;
        state.1 = 0;
        state.0 = 0;
        self.condvar.notify_all();
        if let Some(ms) = timeout_ms {
            let duration = Duration::from_millis(ms).add(Duration::from_nanos(timeout_ns.unwrap_or(0)));
            let (new_state, result) = self.condvar.wait_timeout(state, duration).unwrap();
            state = new_state;
            let notified = !result.timed_out();
            state.0 = thread_id;
            state.1 = count;
            Ok(notified)
        } else {
            state = self.condvar.wait(state).unwrap();
            state.0 = thread_id;
            state.1 = count;
            Ok(true)
        }
    }

    pub fn notify(&self, thread_id: u32) -> Result<(), VmError> {
        let state = self.state.lock().unwrap();
        if state.1 != 0 && state.0 != thread_id {
            return Err(VmError::IllegalMonitorState);
        }
        self.condvar.notify_one();
        Ok(())
    }

    pub fn notify_all(&self, thread_id: u32) -> Result<(), VmError> {
        let state = self.state.lock().unwrap();
        if state.1 != 0 && state.0 != thread_id {
            return Err(VmError::IllegalMonitorState);
        }
        self.condvar.notify_all();
        Ok(())
    }

    pub fn is_owned_by(&self, thread_id: u32) -> bool {
        let state = self.state.lock().unwrap();
        state.1 != 0 && state.0 == thread_id
    }

    pub fn lock_count(&self) -> u32 {
        self.state.lock().unwrap().1
    }
}

/// Global monitor registry - maps object handles to their monitor state.
#[derive(Debug, Default, Clone)]
pub struct MonitorRegistry {
    // Shared across VM clones (threads): a monitor created after
    // Thread.start() must be the same Arc in every thread.
    monitors: Arc<Mutex<HashMap<u32, Arc<MonitorState>>>>,
}

impl MonitorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Get or create a monitor for the given object handle.
    pub fn get_or_create(&mut self, handle: u32) -> Arc<MonitorState> {
        self.monitors
            .lock()
            .unwrap()
            .entry(handle)
            .or_insert_with(|| Arc::new(MonitorState::new()))
            .clone()
    }

    /// Remove a monitor (when object is GC'd).
    pub fn remove(&mut self, handle: u32) {
        self.monitors.lock().unwrap().remove(&handle);
    }

    /// Thread holding the monitor of `handle`, if any.
    pub fn owner(&self, handle: u32) -> Option<u32> {
        let monitors = self.monitors.lock().unwrap();
        let (owner, count) = *monitors.get(&handle)?.state.lock().unwrap();
        (count > 0).then_some(owner)
    }

    /// Monitors held right now: (object, owner thread, holds).
    pub fn held(&self) -> Vec<(u32, u32, u32)> {
        self.monitors.lock().unwrap().iter().filter_map(|(h, m)| {
            let (owner, count) = *m.state.lock().unwrap();
            (count > 0).then_some((*h, owner, count))
        }).collect()
    }

    /// Get all monitored object handles (for GC roots).
    pub fn keys(&self) -> Vec<u32> {
        self.monitors.lock().unwrap().keys().copied().collect()
    }
}

/// A Java thread representation.
#[derive(Debug)]
pub struct JavaThread {
    pub id: u32,
    pub name: String,
    pub handle: u32, // Handle to the java.lang.Thread object
    pub alive: bool,
    /// Ya se llamó a start().
    pub started: bool,
    pub daemon: bool,
    /// Whether the thread has been interrupted
    pub interrupted: bool,
    /// Join handle for the spawned Rust thread (if started)
    pub join_handle: Option<thread::JoinHandle<Result<crate::Outcome, VmError>>>,
    /// Target method index to run when thread starts
    pub target_method_idx: Option<u32>,
    /// Arguments for the target method
    pub target_args: Vec<u32>,
}

impl Clone for JavaThread {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            name: self.name.clone(),
            handle: self.handle,
            alive: self.alive,
            started: self.started,
            daemon: self.daemon,
            interrupted: self.interrupted,
            join_handle: None, // Don't clone the join handle
            target_method_idx: self.target_method_idx,
            target_args: self.target_args.clone(),
        }
    }
}

impl JavaThread {
    pub fn new(id: u32, name: String, handle: u32) -> Self {
        Self {
            id,
            name,
            handle,
            started: false,
            alive: false, // Thread is not alive until start() is called
            daemon: false,
            interrupted: false,
            join_handle: None,
            target_method_idx: None,
            target_args: Vec::new(),
        }
    }
}

/// Thread registry for tracking all Java threads.
#[derive(Debug, Default, Clone)]
pub struct ThreadRegistry {
    threads: HashMap<u32, JavaThread>, // Key: Java object handle
    next_id: u32,
}

impl ThreadRegistry {
    pub fn new() -> Self {
        Self {
            threads: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn register(&mut self, name: String, handle: u32) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let thread = JavaThread::new(id, name, handle);
        self.threads.insert(handle, thread);
        id
    }

    pub fn unregister(&mut self, handle: u32) {
        self.threads.remove(&handle);
    }

    pub fn get(&self, handle: u32) -> Option<&JavaThread> {
        self.threads.get(&handle)
    }

    pub fn get_mut(&mut self, handle: u32) -> Option<&mut JavaThread> {
        self.threads.get_mut(&handle)
    }

    pub fn current_thread_id(&self) -> u32 {
        // In a real multi-threaded implementation, this would use thread-local storage
        // For now, return the first thread or 0
        self.threads.values().next().map(|t| t.id).unwrap_or(0)
    }
}

/// Spawn a new VM thread to execute a method.
/// This is the entry point for Thread.start().
#[allow(dead_code)]
pub fn spawn_thread(
    vm: Arc<Mutex<Vm>>,
    thread_id: u32,
    class_type: String,
    name: String,
    sig: String,
    args: Vec<u32>,
) -> thread::JoinHandle<Result<crate::Outcome, VmError>> {
    thread::spawn(move || {
        let mut vm = vm.lock().unwrap();
        // Set the current thread
        set_current_thread(&mut vm, thread_id);
        // Execute the method
        let method = vm.find_method(&class_type, &name, &sig);
        if let Some(method) = method {
            return vm.exec_method("", &method, &sig, &args, 0);
        }
        Err(VmError::NoSuchMethod("thread target method not found".into()))
    })
}

/// Set the current thread ID in the VM (for Thread.currentThread()).
/// This would normally use thread-local storage.
#[allow(dead_code)]
pub fn set_current_thread(vm: &mut Vm, thread_id: u32) {
    vm.current_thread = thread_id;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monitor_enter_exit() {
        let mut monitor = MonitorState::new();
        let thread_id = 1;

        // Enter multiple times (reentrant)
        monitor.enter(thread_id);
        assert_eq!(monitor.lock_count(), 1);
        monitor.enter(thread_id);
        assert_eq!(monitor.lock_count(), 2);
        monitor.enter(thread_id);
        assert_eq!(monitor.lock_count(), 3);

        // Exit multiple times
        assert!(!monitor.exit(thread_id).unwrap());
        assert_eq!(monitor.lock_count(), 2);
        assert!(!monitor.exit(thread_id).unwrap());
        assert_eq!(monitor.lock_count(), 1);
        assert!(monitor.exit(thread_id).unwrap());
        assert_eq!(monitor.lock_count(), 0);
    }

    #[test]
    fn test_monitor_illegal_exit() {
        let mut monitor = MonitorState::new();
        let thread_id = 1;
        let other_thread = 2;

        monitor.enter(thread_id);
        assert_eq!(monitor.lock_count(), 1);

        // Other thread tries to exit - should fail
        assert!(monitor.exit(other_thread).is_err());
    }

    #[test]
    fn test_monitor_notify_unlocked_ok() {
        let mut monitor = MonitorState::new();
        // notify/notify_all on an unlocked monitor must not error (lenient check: count == 0).
        assert!(monitor.notify(1).is_ok());
        assert!(monitor.notify_all(1).is_ok());
        assert_eq!(monitor.lock_count(), 0);
    }

    #[test]
    fn test_monitor_wait_timeout() {
        let mut monitor = MonitorState::new();
        let thread_id = 1;
        monitor.enter(thread_id);
        // wait() with a short timeout returns false (timed out) when nobody notifies.
        let notified = monitor.wait(thread_id, Some(50), None).unwrap();
        assert!(!notified);
        assert_eq!(monitor.lock_count(), 1);
        monitor.exit(thread_id).unwrap();
    }
}