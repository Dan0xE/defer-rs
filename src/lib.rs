#![doc = include_str!("../README.md")]

use std::collections::VecDeque;

#[cfg(not(doc))]
pub use defer_rs_impl::{defer_scope, defer_scope_init};

#[doc(hidden)]
pub use defer_rs_impl::__defer_impl;

#[doc(hidden)]
pub struct __MoveOnly<T>(pub T);

/// A utility struct for deferred execution of a closure.
///
/// The `Defer` struct allows you to execute a closure once the `Defer` instance goes out of scope.
/// It is commonly used for resource management, cleanup, or any other deferred actions.
///
/// **Note: `Defer` MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closure!**
///
/// # Example
///
/// ```
/// use defer_rs::*;
///
/// # fn acquire_resource(){}
/// # fn release_resource(_: ()){}
///
/// fn main() {
///     let resource = acquire_resource();
///
///     // Create a `Defer` instance with a closure that will be executed when it goes out of scope.
///     let cleanup = Defer::new(|| {
///         release_resource(resource);
///     });
///
///     // ... do some work ...
///
///     // The closure will be executed automatically when `cleanup` goes out of scope.
/// }
/// ```
///
/// See also: [`defer!`], and [`DeferGroup`].
#[must_use = "Defer MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closure!"]
pub struct Defer<T: FnOnce()>(Option<T>);

impl<T: FnOnce()> Defer<T> {
    /// Creates a new `Defer` instance with the given deferred closure.
    ///
    /// The closure will be executed when the `Defer` instance goes out of scope.
    ///
    /// **Note: `Defer` MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closure!**
    ///
    /// # Example
    ///
    /// ```rust
    /// use defer_rs::Defer;
    ///
    /// let defer_instance = Defer::new(|| {
    ///     println!("Deferred action executed!");
    /// });
    ///
    /// // ... other code ...
    ///
    /// // The deferred action will be executed when `defer_instance` goes out of scope.
    /// ```
    pub fn new(deferred: T) -> Self {
        Self(Some(deferred))
    }
}

impl<T: FnOnce()> Drop for Defer<T> {
    fn drop(&mut self) {
        if let Some(deferred) = self.0.take() {
            deferred();
        }
    }
}

/// A utility struct for explicitly scoped deferred execution of closures.
///
/// The `DeferGroup` allows you to add closures (functions) that will be executed
/// when the `DeferGroup` instance goes out of scope. It is particularly useful
/// for resource cleanup or deferred actions.
///
/// **Note: `DeferGroup` MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closures!**
///
/// **Note:** `DeferGroup` stores `Box<dyn FnOnce()>` and is therefore `!Send`, so it cannot be held across an `.await` point in a `Send` future. Use [`SendDeferGroup`] when you need a `Send` group (or [`Defer`], which is `Send` when its closure is `Send`).
///
/// # Example
///
/// ```rust
/// use defer_rs::DeferGroup;
///
/// let mut defer_group = DeferGroup::new();
///
/// // Add a function to be executed when `defer_group` goes out of scope
/// defer_group.add(Box::new(|| {
///     println!("Deferred action: Cleaning up resources...");
/// }));
///
/// // Some other code...
///
/// // The deferred (queued) actions will be executed here, when the `defer_group` is dropped.
/// ```
///
/// See also: [`defer_scope!`], [`defer_scope_init!`], [`Defer`], and [`defer!`].
#[must_use = "DeferGroup MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closure!"]
pub struct DeferGroup<'a>(VecDeque<Box<dyn FnOnce() + 'a>>);

impl<'a> DeferGroup<'a> {
    /// Creates a new `DeferGroup`.
    ///
    /// **Note: `DeferGroup` MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closures!**
    ///
    /// # Example
    ///
    /// ```
    /// use defer_rs::DeferGroup;
    ///
    /// let mut defer_group = DeferGroup::new();
    /// // Add deferred actions...
    /// ```
    pub fn new() -> Self {
        Self(VecDeque::new())
    }

    /// Adds a deferred closure to the start (0-index) of the `DeferGroup` queue.
    ///
    /// The closures queued in `DeferGroup` will be executed first to last
    /// when the the `DeferGroup` instance goes out of scope.
    ///
    /// # Example
    ///
    /// ```
    /// use defer_rs::DeferGroup;
    ///
    /// let mut defer_group = DeferGroup::new();
    /// {
    ///     defer_group.add(Box::new(|| {
    ///         println!("This will be printed 2nd");        
    ///     }));
    ///     defer_group.add(Box::new(|| {
    ///         println!("This will be printed 1st");
    ///     }));
    /// }
    /// ```
    pub fn add(&mut self, f: Box<dyn FnOnce() + 'a>) {
        self.0.push_front(f);
    }

    /// Pushes a deferred closure to the end of the `DeferGroup` queue.
    ///
    /// The closures queued in `DeferGroup` will be executed first to last
    /// when the the `DeferGroup` instance goes out of scope.
    ///
    /// # Example
    ///
    /// ```
    /// use defer_rs::DeferGroup;
    ///
    /// let mut defer_group = DeferGroup::new();
    /// {
    ///     defer_group.push(Box::new(|| {
    ///         println!("This will be printed 1st");
    ///     }));
    ///     defer_group.push(Box::new(|| {
    ///         println!("This will be printed 2nd");        
    ///     }));
    /// }    
    /// ```
    pub fn push(&mut self, f: Box<dyn FnOnce() + 'a>) {
        self.0.push_back(f);
    }
}

impl Default for DeferGroup<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DeferGroup<'_> {
    fn drop(&mut self) {
        run_all(&mut self.0);
    }
}

/// A `Send` variant of [`DeferGroup`] for explicitly scoped deferred execution across thread or async `.await` boundaries.
///
/// Unlike [`DeferGroup`], `SendDeferGroup` requires queued closures to be `Send`, making the group itself `Send`
/// so it can be held across `.await` points in `Send` futures or moved across threads.
///
/// **Note: `SendDeferGroup` MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closures!**
///
/// # Example
///
/// ```rust
/// use defer_rs::SendDeferGroup;
///
/// let mut defer_group = SendDeferGroup::new();
/// defer_group.add(Box::new(|| {
///     println!("Deferred action executed!");
/// }));
/// ```
///
/// See also: [`DeferGroup`], [`defer_scope_init!`], [`defer_scope!`], [`Defer`], and [`defer!`].
#[must_use = "SendDeferGroup MUST be bound to a variable to function properly; otherwise, it will be dropped immediately, executing the enclosed closure!"]
pub struct SendDeferGroup<'a>(VecDeque<Box<dyn FnOnce() + Send + 'a>>);

impl<'a> SendDeferGroup<'a> {
    /// Creates a new `SendDeferGroup`.
    pub fn new() -> Self {
        Self(VecDeque::new())
    }

    /// Adds a deferred `Send` closure to the start (0-index) of the `SendDeferGroup` queue.
    pub fn add(&mut self, f: Box<dyn FnOnce() + Send + 'a>) {
        self.0.push_front(f);
    }

    /// Pushes a deferred `Send` closure to the end of the `SendDeferGroup` queue.
    pub fn push(&mut self, f: Box<dyn FnOnce() + Send + 'a>) {
        self.0.push_back(f);
    }
}

impl Default for SendDeferGroup<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SendDeferGroup<'_> {
    fn drop(&mut self) {
        run_all(&mut self.0);
    }
}

fn run_all<F: FnOnce()>(queue: &mut VecDeque<F>) {
    struct UnwindGuard<'a, F: FnOnce()>(&'a mut VecDeque<F>);

    impl<F: FnOnce()> Drop for UnwindGuard<'_, F> {
        fn drop(&mut self) {
            run_all(self.0);
        }
    }

    let guard = UnwindGuard(queue);
    while let Some(deferred) = guard.0.pop_front() {
        deferred();
    }
    std::mem::forget(guard);
}

/// A macro for deferring execution of code until the current scope exits.
///
/// The `defer!` macro allows you to specify code that should be executed when the current
/// scope (such as a function or block) is exited, regardless of whether the exit occurs normally
/// or due to an early return, panic, or other unwinding.
///
/// # Examples
///
/// ## Basic usage:
///
/// ```rust
/// use defer_rs::defer;
/// defer! {
///     println!("This will be executed when the current scope exits.");
/// }
/// ```
/// ### Expands to:
/// ```rust
/// let ___deferred_code = ::defer_rs::Defer::new( || {
///     println!("This will be executed when the current scope exits.");
/// });
/// ```
///
/// ## Multiple statements:
/// Multiple statements also work (enclosed in a block or not).
///
/// ```rust
/// use defer_rs::defer;
/// defer! {
///     println!("1st statement.");
///     println!("2nd statement.");
/// }
/// ```
/// ### Expands to:
///
/// ```rust
/// let ___deferred_code = ::defer_rs::Defer::new( || {
///     println!("1st statement.");
///     println!("2nd statement.");
/// });
/// ```
///
/// ## Move capturred values:
/// Sometimes it's necessary to `move` the values capturred from the environment into the generated closure,
/// in this case `move` can be added before the deferred statements and it will be added to the closure.
///
/// ```rust
/// use defer_rs::defer;
/// let val = "Variable that must be passed by value!";
/// defer!( move {
///     println!("`val` is captured by value!");
///     println!("{}", val);
/// });
/// ```
/// ### Expands to:
///
/// ```rust
/// let val = "Variable that must be passed by value!";
/// let ___deferred_code = ::defer_rs::Defer::new( move || {
///     println!("`val` is captured by value!");
///     println!("{}", val);
/// });
/// ```
///
/// ## Immediately evaluating passed arguments:
/// A common pattern in languages with a `defer` keyword (i.e., `Go`),
/// is to defer a single function/method call,
/// in that case, arguments passed to the call are usually evaluated immediately,
/// this can be mimicked using the `defer!` macro on a single call expression.
/// This behavior can easily be disabled by postfixing the call expression with a `;`.
///
/// Note: `move` cannot be used when the macro is used this way,
/// as it's implied for function calls. For method calls (`receiver.method(arg)`),
/// `arg` is evaluated immediately at defer time while `receiver` is evaluated at drop time
/// so the receiver isn't moved or held borrowed across the scope.
///
/// ```rust
/// use defer_rs::defer;
/// use std::cell::Cell;
///
/// fn print(to_print: String) {
///     println!("{to_print}");
/// }
///
/// let x = Cell::new(0);   
/// // This will evaluate the arguments passed to the invoked at function at time of macro invocation (now), results in `0`
/// defer!(print(format!("Var x now is: {}", x.get())));
/// // This will evaluate the arguments passed to the invoked at function at call time (deferred-to time, later), results in `3`
/// defer!(print(format!("Var x later is: {}", x.get())););
/// x.set(3);
/// ```
/// ### Expands to:
///
/// ```rust
/// use std::cell::Cell;
///
/// fn print(to_print: String) {
///     println!("{to_print}");
/// }
///
/// let x = Cell::new(0);
/// let (mut ___deferred_code_func, ___deferred_code_captured_args) =
///     (print, (format!("Var x now is: {}", x.get()), ));
/// let ___deferred_code = ::defer_rs::Defer::new(move || {
///     ___deferred_code_func(___deferred_code_captured_args.0);
/// });
/// let ___deferred_code = ::defer_rs::Defer::new(|| {
///     print(format!("Var x later is: {}", x.get()))
/// });
/// x.set(3);
/// ```
///
/// See also: [`Defer`], [`DeferGroup`], and [`defer_scope!`].
#[macro_export]
macro_rules! defer {
    ($($tt:tt)*) => {
        $crate::__defer_impl! { $crate; $($tt)* }
    };
}

/// A macro for deferring execution of code until the closest scope containing a previously invoked [`defer_scope_init!`] macro ends.
///
/// Use `defer_scope!` when you want to defer execution not to the end of the current active scope, but to the end of a larger parent scope.
/// The specific parent scope is determined by invoking `defer_scope_init!`.
///
/// **Important Notes**:
/// - The [`defer_scope_init!`] macro **must** be invoked before using `defer_scope!`, and both macros must share a scope.
/// - You can invoke the `defer_scope!` macro multiple times for a given `defer_scope_init!` invocation.
/// - Due to Rust's macro hygiene, invoking `defer_scope!` inside a user-defined `macro_rules!` macro cannot see an outer `defer_scope_init!()`.
/// - The default `defer_scope_init!()` group is `!Send`; use `defer_scope_init!(send)` if it needs to be held across `.await` points in a `Send` future (unlike [`defer!`], which is `Send` when its captures are).
///
/// # Examples
///
/// ## Basic usage:
///
/// ```rust
/// use defer_rs::{defer_scope, defer_scope_init};
///
/// defer_scope_init!();
/// defer_scope! {
///     println!("This will be executed when `defer_scope_init!()`'s scope exits.");
/// }
/// ```
/// ### Expands to:
/// ```rust
/// let mut ___deferred_code_group = ::defer_rs::DeferGroup::new();
///  ___deferred_code_group.add(Box::new(( || {
///     println!("This will be executed when `defer_scope_init!()`'s scope exits.");
/// })));
/// ```
///
/// Ignoring the ability to specify the scope and the need for invoking `defer_scope_init!` beforehand,
/// `defer_scope!` is otherwise identical to [`defer!`].
///
/// For more usage examples, refer to the documentation for the [`defer!`] macro,
/// simply replace `defer!` with `defer_scope!` and add an invocation of [`defer_scope_init!`] beforehand.
///
/// See also: [`DeferGroup`], [`defer_scope_init!`], and [`defer!`].
#[cfg(doc)]
#[macro_export]
macro_rules! defer_scope { ($($tt:tt)*) => { ... } }

/// Initializes a [DeferGroup], which is an empty collection of closures to run at the end of the scope containing the invocation.
/// It provides no functionality by itself and should be called before any [defer_scope!] invocation(s).
///
/// Pass no arguments for a standard (`!Send`) scope, or pass `send` (`defer_scope_init!(send)`) for a `Send` scope
/// that can be held across `.await` points in `Send` futures.
///
/// **Notes:**
/// - `defer_scope_init!()` is `!Send` (stores `Box<dyn FnOnce()>`); use `defer_scope_init!(send)` when you need a `Send` scope.
/// - Due to Rust's macro hygiene, a `defer_scope!` invoked inside a user-defined `macro_rules!` macro cannot see an outer `defer_scope_init!()`.
///
/// # Usage
///
/// ```rust
/// defer_rs::defer_scope_init!();
/// // Or for a `Send` scope:
/// defer_rs::defer_scope_init!(send);
/// ```
/// ## Expands to:
/// ```rust
/// let mut ___deferred_code_group = ::defer_rs::DeferGroup::new();
/// ```
///
/// For more detailed examples, refer to the documentation for [defer_scope!].
///
/// See also: [`DeferGroup`], [`SendDeferGroup`], [`defer_scope!`], and [`defer!`].
#[cfg(doc)]
#[macro_export]
macro_rules! defer_scope_init {
    () => { ... };
    (send) => { ... };
}

#[cfg(test)]
#[allow(unused)]
mod tests {
    // use super::*;
    use super::{defer, defer_scope, defer_scope_init, Defer, DeferGroup, SendDeferGroup};
    use std::cell::{Cell, RefCell};

    use std::io::Write;

    fn print(to_print: String) {
        println!("{to_print}");
    }

    fn add_to_buffer(to_add: String, buff: &RefCell<Vec<u8>>) {
        writeln!(buff.borrow_mut(), "{to_add}");
    }

    #[test]
    fn test_execution_order() {
        let buff = RefCell::new(Vec::new());
        let val = Cell::new(0);

        {
            defer_scope_init!();
            {
                // This to ensure that the deferred statments are executed in the correct order
                defer_scope!({
                    let res = b"This will be printed 1st, x is: 1\nThis will be printed 2nd\nThis will be printed 3rd\nThis will be printed 4th\nThis will be printed 5th\nThis will be printed 6th\nThis will be printed 7th\nThis will be printed 8th, x is: 3\nThis will be printed 9th\nThis will be printed 10th, x is: 0\nThis will be printed 11th\nThis will be printed 12th\nThis will be printed 13th/last\n";
                    assert_eq!(*buff.borrow(), res.to_vec());
                });
                // The macro deferrs execution of the code passed to it to the end of the scope of the nearest DeferGroup going up
                defer_scope!(
                    writeln!(buff.borrow_mut(), "This will be printed 13th/last");
                );

                defer_scope!(
                writeln!(buff.borrow_mut(), "This will be printed 12th");
                );

                {
                    let val = Cell::new(1);
                    // Define a new DeferGroup
                    defer_scope_init!();

                    // This will evaluate the arguments passed to the invoked function at time of macro invocation (now), results in `1`
                    // Using `defer!` here instead of `defer_scope!` will result in identical behavior!
                    defer_scope!(add_to_buffer(
                        format!("This will be printed 1st, x is: {}", val.get()),
                        &buff
                    ));
                    val.set(3);
                }

                // `defer!` will delay the execution of code passed to it until the end of it's containg scope!
                defer! {
                    writeln!(buff.borrow_mut(), "This will be printed 3rd");
                    writeln!(buff.borrow_mut(), "This will be printed 4th");
                };

                defer_scope! {
                    writeln!(buff.borrow_mut(), "This will be printed 11th");
                };

                defer! {
                    writeln!(buff.borrow_mut(), "This will be printed 2nd");
                };
            }
            writeln!(buff.borrow_mut(), "This will be printed 5th");

            // This will evaluate the arguments passed to the invoked at function at time of macro invocation (now), results in `0`
            defer_scope!(add_to_buffer(
                format!("This will be printed 10th, x is: {}", val.get()),
                &buff
            ));

            // This will evaluate the arguments passed to the invoked at function at call time (deferred-to time, later), results in `3`
            defer!({
                add_to_buffer(
                    format!("This will be printed 8th, x is: {}", val.get()),
                    &buff,
                )
            });
            val.set(3);

            defer_scope! {
                writeln!(buff.borrow_mut(), "This will be printed 9th");
            };

            writeln!(buff.borrow_mut(), "This will be printed 6th");

            defer! {
                writeln!(buff.borrow_mut(), "This will be printed 7th");
            };
        }
    }

    #[test]
    fn test_defer_macro_execution() {
        let val = Cell::new(0);
        {
            defer!(val.set(1));
            assert_eq!(val.get(), 0);
        }
        assert_eq!(val.get(), 1);
    }

    #[test]
    fn test_defer_struct() {
        let val = Cell::new(0);
        {
            let _deferred = Defer::new(|| val.set(1));
            assert_eq!(val.get(), 0);
        }
        assert_eq!(val.get(), 1);
    }

    #[test]
    fn test_defer_scoped_macro_execution() {
        let val = Cell::new(0);
        {
            defer_scope_init!();
            {
                defer_scope!(val.set(1));
                assert_eq!(val.get(), 0);
            }
            assert_eq!(val.get(), 0);
        }
        assert_eq!(val.get(), 1)
    }

    #[test]
    fn test_defer_group() {
        let val = Cell::new(0);
        {
            let mut deferred = DeferGroup::new();
            {
                deferred.add(Box::new(|| val.set(1)));
                assert_eq!(val.get(), 0);
            }
            assert_eq!(val.get(), 0);
        }
        assert_eq!(val.get(), 1)
    }

    #[test]
    fn test_defer_macro_immediate_args_eval() {
        let buff = RefCell::new(Vec::new());
        let buff2 = RefCell::new(Vec::new());
        let val = Cell::new(0);

        defer! {
            let res = b"x is: 3\n";
            assert_eq!(*buff.borrow(), res.to_vec());

            let res = b"x is: 0\n";
            assert_eq!(*buff2.borrow(), res.to_vec());
        };

        // This will evaluate the arguments passed to the invoked at function at call time (deferred-to time, later), results in `3`
        defer!(
            add_to_buffer(
                format!("x is: {}", val.get()),
                &buff
            );
        );

        // This will evaluate the arguments passed to the invoked at function at time of macro invocation (now), results in `0`
        defer!(add_to_buffer(format!("x is: {}", val.get()), &buff2));
        val.set(3);
    }

    #[test]
    fn test_defer_scope_macro_immediate_args_eval() {
        let buff = RefCell::new(Vec::new());
        let buff2 = RefCell::new(Vec::new());
        let val = Cell::new(0);
        defer_scope_init!();
        defer_scope! {
            let res = b"x is: 3\n";
            assert_eq!(*buff.borrow(), res.to_vec());

            let res = b"x is: 0\n";
            assert_eq!(*buff2.borrow(), res.to_vec());
        };

        // This will evaluate the arguments passed to the invoked at function at call time (deferred-to time, later), results in `3`
        defer_scope!(
            add_to_buffer(
                format!("x is: {}", val.get()),
                &buff
            );
        );

        // This will evaluate the arguments passed to the invoked at function at time of macro invocation (now), results in `0`
        defer_scope!(add_to_buffer(format!("x is: {}", val.get()), &buff2));
        val.set(3);
    }

    #[test]
    fn test_method_call_immediate_args() {
        let a = Cell::new(0);
        let b = Cell::new(0);
        let x = Cell::new(1);

        {
            defer_scope_init!();
            defer!(a.set(x.get()));
            defer_scope!(b.set(x.get()));
            x.set(2);
        }

        assert_eq!(a.get(), 1);
        assert_eq!(b.get(), 1);
    }

    #[test]
    fn test_defer_group_runs_all_on_panic() {
        let log = RefCell::new(Vec::new());

        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut group = DeferGroup::new();
            group.add(Box::new(|| log.borrow_mut().push(1)));
            group.add(Box::new(|| {
                log.borrow_mut().push(2);
                panic!("boom");
            }));
            group.add(Box::new(|| log.borrow_mut().push(3)));
        }));

        assert!(res.is_err());
        assert_eq!(*log.borrow(), vec![3, 2, 1]);
    }

    #[test]
    fn test_send_defer_group() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let val = Arc::new(AtomicUsize::new(0));
        let val_clone = Arc::clone(&val);

        let mut group = SendDeferGroup::new();
        group.add(Box::new(move || {
            val_clone.store(1, Ordering::SeqCst);
        }));

        std::thread::spawn(move || drop(group)).join().unwrap();
        assert_eq!(val.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_defer_scope_init_send() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn assert_send<T: Send>(_: &T) {}

        let val = AtomicUsize::new(0);
        let fut = async {
            defer_scope_init!(send);
            defer_scope!(val.store(1, Ordering::SeqCst));
            async {}.await;
        };

        assert_send(&fut);
    }
}