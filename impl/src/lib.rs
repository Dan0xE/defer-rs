use quote::quote;
use syn::{
    parse::{discouraged::Speculative, Parse, ParseStream},
    Attribute, Expr, ExprCall, ExprMethodCall, Ident, Index, Path, Stmt, Token,
};

struct DeferStmtExpr {
    move_kw: Option<Token![move]>,
    deferred: Vec<Stmt>,
}

impl Parse for DeferStmtExpr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // `Token![|]` matches both `|` and `||` in `syn`, so this catches `move |...|` and `move ||`.
        let is_move_closure = input.peek(Token![move]) && input.peek2(Token![|]);

        let move_kw = if is_move_closure {
            None
        } else {
            input.parse::<Option<Token![move]>>()?
        };

        if let Some(move_kw) = move_kw {
            if input.is_empty() {
                return Err(syn::Error::new(
                    move_kw.span,
                    "expected statements after `move`",
                ));
            }
        }

        let deferred = input.call(syn::Block::parse_within)?;

        Ok(Self { move_kw, deferred })
    }
}

enum DeferKind {
    Call(ExprCall),
    MethodCall(ExprMethodCall),
    Stmts(DeferStmtExpr),
}

impl Parse for DeferKind {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let fork = input.fork();

        if let Ok(mut expr) = fork.parse::<Expr>() {
            if fork.is_empty() {
                let mut outer_attrs = Vec::new();

                // Unwrap invisible `Delimiter::None` groups injected by `macro_rules!` `:expr` fragments.
                while let Expr::Group(group) = expr {
                    outer_attrs.extend(group.attrs);
                    expr = *group.expr;
                }

                let kind = match expr {
                    Expr::Call(mut call) => {
                        call.attrs.splice(0..0, outer_attrs);
                        Some(Self::Call(call))
                    }

                    Expr::MethodCall(mut call) => {
                        call.attrs.splice(0..0, outer_attrs);
                        Some(Self::MethodCall(call))
                    }

                    _ => None,
                };

                if let Some(kind) = kind {
                    input.advance_to(&fork);
                    return Ok(kind);
                }
            }
        }

        Ok(Self::Stmts(input.parse()?))
    }
}

impl DeferKind {
    fn has_expect_attr(attrs: &[Attribute]) -> bool {
        fn meta_has_expect(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<bool> {
            if meta.path.is_ident("cfg_attr") {
                let mut found = false;
                meta.parse_nested_meta(|nested| {
                    if meta_has_expect(&nested)? {
                        found = true;
                    }
                    Ok(())
                })?;
                return Ok(found);
            }

            if meta.input.peek(syn::token::Paren) {
                let _content;
                syn::parenthesized!(_content in meta.input);
            } else if meta.input.peek(Token![=]) {
                let _val: Expr = meta.value()?.parse()?;
            }

            Ok(meta.path.is_ident("expect"))
        }

        attrs.iter().any(|attr| {
            if attr.path().is_ident("expect") {
                return true;
            }

            if attr.path().is_ident("cfg_attr") {
                let mut found = false;
                let _ = attr.parse_nested_meta(|meta| {
                    if meta_has_expect(&meta)? {
                        found = true;
                    }
                    Ok(())
                });
                return found;
            }

            false
        })
    }

    fn expand(self, krate: Option<&Path>) -> proc_macro::TokenStream {
        let mixed = proc_macro::Span::mixed_site().into();
        let args_ident = Ident::new("___deferred_code_captured_args", mixed);

        let (call_attrs, bind_args, closure) = match self {
            Self::Call(call) => {
                let func = call.func;
                let args = call.args.iter();
                let indices = (0..args.len()).map(Index::from);

                let func_ident = Ident::new("___deferred_code_func", mixed);
                let bind = quote! {
                    let (mut #func_ident, #args_ident) = (#func, ( #( #args, )* ));
                };
                let closure = quote! {
                    move || {
                        #func_ident(#(#args_ident.#indices, )*);
                    }
                };

                (call.attrs, Some(bind), closure)
            }

            Self::MethodCall(call) => {
                let receiver = call.receiver;
                let method = call.method;
                let turbofish = call.turbofish;
                let args = call.args.iter();
                let indices = (0..args.len()).map(Index::from);

                // Wrap args in a non-Copy wrapper so only the args move into the closure
                // (via `{ #args_ident }.0`), leaving the receiver free to be borrowed normally.
                let bind = match krate {
                    Some(krate) => quote! {
                        let #args_ident = #krate::__MoveOnly(( #( #args, )* ));
                    },
                    None => quote! {
                        let #args_ident = ( #( #args, )* );
                        let #args_ident = {
                            struct __MoveOnly<T>(T);
                            __MoveOnly(#args_ident)
                        };
                    },
                };
                let closure = quote! {
                    || {
                        let #args_ident = { #args_ident }.0;
                        #receiver.#method #turbofish (#(#args_ident.#indices, )*);
                    }
                };

                (call.attrs, Some(bind), closure)
            }

            Self::Stmts(DeferStmtExpr { move_kw, deferred }) => {
                let closure = quote! {
                    #move_kw || {
                        #(#deferred)*;
                    }
                };

                (Vec::new(), None, closure)
            }
        };

        let Some(krate) = krate else {
            let body = quote! {
                {
                    #bind_args
                    ___deferred_code_group.0.push_front(::std::boxed::Box::new(#closure));
                }
            };

            if call_attrs.is_empty() {
                return body.into();
            }

            return quote! {
                {
                    #(#call_attrs)*
                    #body
                }
            }
            .into();
        };

        let defer_ident = Ident::new("___deferred_code", mixed);

        // `#[expect(...)]` cannot be duplicated across two `let` statements without
        // triggering `unfulfilled_lint_expectations` on whichever statement doesn't fire the lint.
        if Self::has_expect_attr(&call_attrs) {
            return quote! {
                #(#call_attrs)*
                let #defer_ident = {
                    #bind_args
                    #krate::Defer::new(#closure)
                };
            }
            .into();
        }

        let bind_args = bind_args.map(|bind| {
            quote! {
                #(#call_attrs)*
                #bind
            }
        });

        quote! {
            #bind_args
            #(#call_attrs)*
            let #defer_ident = #krate::Defer::new(#closure);
        }
        .into()
    }
}

struct DeferImplInput {
    krate: Path,
    kind: DeferKind,
}

impl Parse for DeferImplInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let krate = input.parse()?;
        let _semi: Token![;] = input.parse()?;
        let kind = input.parse()?;

        Ok(Self { krate, kind })
    }
}

#[doc(hidden)]
#[proc_macro]
pub fn __defer_impl(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let DeferImplInput { krate, kind } = syn::parse_macro_input!(input as DeferImplInput);
    kind.expand(Some(&krate))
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
/// - The default `defer_scope_init!()` group is `!Send`; use `defer_scope_init!(send)` if it needs to be held across `.await` points in a `Send` future (unlike [`defer!`](https://docs.rs/defer_rs/latest/defer_rs/macro.defer.html), which is `Send` when its captures are).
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
/// `defer_scope!` is otherwise identical to [`defer!`](https://docs.rs/defer_rs/latest/defer_rs/macro.defer.html).
///
/// For more usage examples, refer to the documentation for the [`defer!`](https://docs.rs/defer_rs/latest/defer_rs/macro.defer.html) macro, 
/// simply replace `defer!` with `defer_scope!` and add an invocation of [`defer_scope_init!`] beforehand.
///
/// See also: [`DeferGroup`](https://docs.rs/defer_rs/latest/defer_rs/struct.DeferGroup.html), [`defer_scope_init!`], and [`defer!`](https://docs.rs/defer_rs/latest/defer_rs/macro.defer.html).
// THIS DOC COMMENT MUST BE KEPT IN SYNC WITH THE DOC COMMENT ON THE FAKE `cfg(doc)` `defer_scope!` DECLARTIVE MACRO IN THE PARENT `defer_rs` CRATE!
#[doc(hidden)]
// A proc_macro is used instead of `macro_rules` to bypass identifier hygiene
#[proc_macro]
pub fn defer_scope(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let kind = syn::parse_macro_input!(input as DeferKind);
    kind.expand(None)
}


struct DeferScopeInitInput {
    send: bool,
}

impl Parse for DeferScopeInitInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self { send: false });
        }

        let err_msg = "defer_scope_init! takes no arguments, or `send` for a `Send` scope";
        let ident: Ident = input.parse().map_err(|_| input.error(err_msg))?;

        if ident != "send" {
            return Err(syn::Error::new(ident.span(), err_msg));
        }

        Ok(Self { send: true })
    }
}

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
/// See also: [`DeferGroup`](https://docs.rs/defer_rs/latest/defer_rs/struct.DeferGroup.html), [`SendDeferGroup`](https://docs.rs/defer_rs/latest/defer_rs/struct.SendDeferGroup.html), [`defer_scope!`], and [`defer!`](https://docs.rs/defer_rs/latest/defer_rs/macro.defer.html).
// THIS DOC COMMENT MUST BE KEPT IN SYNC WITH THE DOC COMMENT ON THE FAKE `cfg(doc)` `defer_scope_init!` DECLARTIVE MACRO IN THE PARENT `defer_rs` CRATE!
#[doc(hidden)]
// This is used to bypass `macro_rules` identifier hygiene
#[proc_macro]
pub fn defer_scope_init(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let DeferScopeInitInput { send } = syn::parse_macro_input!(input as DeferScopeInitInput);
    let send_bound = send.then(|| quote! { + ::core::marker::Send });

    // Inline a self-contained group type so this macro doesn't depend on the `defer_rs` crate name
    // (direct proc macros can't use `$crate` without breaking `___deferred_code_group` hygiene).
    quote! {
        let mut ___deferred_code_group = {
            type __Task<'a> = ::std::boxed::Box<dyn ::core::ops::FnOnce() #send_bound + 'a>;

            struct __DeferGroup<'a>(pub ::std::collections::VecDeque<__Task<'a>>);

            impl ::core::ops::Drop for __DeferGroup<'_> {
                fn drop(&mut self) {
                    fn run_all<'a>(queue: &mut ::std::collections::VecDeque<__Task<'a>>) {
                        struct UnwindGuard<'b, 'a>(
                            &'b mut ::std::collections::VecDeque<__Task<'a>>,
                        );

                        impl ::core::ops::Drop for UnwindGuard<'_, '_> {
                            fn drop(&mut self) {
                                run_all(self.0);
                            }
                        }

                        let guard = UnwindGuard(queue);
                        while let ::core::option::Option::Some(deferred) = guard.0.pop_front() {
                            deferred();
                        }
                        ::core::mem::forget(guard);
                    }

                    run_all(&mut self.0);
                }
            }

            __DeferGroup(::std::collections::VecDeque::new())
        };
    }
    .into()
}
