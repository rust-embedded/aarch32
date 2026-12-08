//! Macros for the aarch32-rt library
//!
//! Provides `#[entry]`, `#[exception(...)]` and `#[irq]` attribute macros.
//!
//! Do not use this crate directly.
//!
//! Based on <https://github.com/rust-embedded/cortex-m/tree/c-m-rt-v0.7.5/cortex-m-rt/macros>.

extern crate proc_macro;

use proc_macro::{TokenStream, TokenTree};
use proc_macro2::Span;
use quote::quote;
use syn::{
    parse, parse_macro_input, spanned::Spanned, AttrStyle, Attribute, ItemFn, ReturnType, Type,
};

/// Attaches your main function to the start-up code in `aarch32-rt`.
///
/// When placed on a function like:
///
/// ```rust ignore
/// #[entry]
/// pub extern "C" fn foo() -> ! {
///     todo!()
/// }
/// ```
///
/// You get something like:
///
/// ```rust
/// const _: () = const { let _: extern "C" fn() -> ! = foo; };
/// #[export_name = "kmain"]
/// pub extern "C" fn foo() -> ! {
///     todo!()
/// }
/// ```
///
/// The symbol `kmain` is what the assembly code in aarch32-rt start-up code
/// will jump to, so we apply an `export_name` to your function.
///
/// In addition, your function must be `extern "C"` so it is sound to call from
/// assembly, and we do a 'const' variable assignment to verify that.
#[proc_macro_attribute]
pub fn entry(args: TokenStream, input: TokenStream) -> TokenStream {
    let f = parse_macro_input!(input as ItemFn);

    let expected_main_signature = if f.sig.unsafety.is_none() {
        quote!(extern "C" fn() -> !)
    } else {
        quote!(unsafe extern "C" fn() -> !)
    };

    if let Err(error) = check_attr_whitelist(&f.attrs, VectorKind::Entry) {
        return error;
    }

    if !args.is_empty() {
        return parse::Error::new(Span::call_site(), "This attribute accepts no arguments")
            .to_compile_error()
            .into();
    }

    let ident = f.sig.ident.clone();

    quote!(
        const _: () = const { let _: #expected_main_signature = #ident; };
        #[export_name = "kmain"]
        #f
    )
    .into()
}

/// The set of exceptions we can handle.
#[derive(Debug, PartialEq)]
enum Exception {
    Undefined,
    SupervisorCall,
    HypervisorCall,
    PrefetchAbort,
    DataAbort,
    Irq,
}

impl std::fmt::Display for Exception {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Exception::Undefined => write!(f, "Undefined"),
            Exception::SupervisorCall => write!(f, "SupervisorCall"),
            Exception::HypervisorCall => write!(f, "HypervisorCall"),
            Exception::PrefetchAbort => write!(f, "PrefetchAbort"),
            Exception::DataAbort => write!(f, "DataAbort"),
            Exception::Irq => write!(f, "Irq"),
        }
    }
}

/// Attaches an exception handling function to the assembly language trampolines
/// in `aarch32-rt`.
///
/// When placed on a function like:
///
/// ```rust ignore
/// #[exception(Undefined)]
/// extern "C" fn foo(addr: usize) -> ! {
///     todo!()
/// }
/// ```
///
/// You get something like:
///
/// ```rust
/// const _: () = const { let _: extern "C" fn(usize) -> ! = foo; };
/// #[export_name = "_undefined_handler"]
/// extern "C" fn foo(addr: usize) -> ! {
///     todo!()
/// }
/// ```
///
/// The supported arguments are:
///
/// | Exception Type | Function Signature                                                    | Exported Symbol Name      |
/// |----------------|-----------------------------------------------------------------------|---------------------------|
/// | SupervisorCall | `extern "C" fn(u32, &Frame) -> u32`                                   | `_svc_handler`            |
/// | HypervisorCall | `extern "C" fn(u32, &Frame) -> u32`                                   | `_hvc_handler`            |
/// | Undefined      | `extern "C" fn(usize) -> !` or `unsafe extern "C" fn(usize) -> usize` | `_undefined_handler`      |
/// | PrefetchAbort  | `extern "C" fn(usize) -> !` or `unsafe extern "C" fn(usize) -> usize` | `_prefetch_abort_handler` |
/// | DataAbort      | `extern "C" fn(usize) -> !` or `unsafe extern "C" fn(usize) -> usize` | `_data_abort_handler`     |
/// | Irq            | `extern "C" fn()`                                                     | `_irq_handler`            |
///
/// Note that most people should prefer `#[irq]` over `#[exception(Irq)]`
/// because interrupts are not usually considered to to be a form of exception.
///
/// We do a 'const' variable assignment to verify that the function signature is
/// correct.
#[proc_macro_attribute]
pub fn exception(args: TokenStream, input: TokenStream) -> TokenStream {
    handle_vector(args, input, VectorKind::Exception)
}

/// Attaches an IRQ handling function to the assembly language trampolines
/// in `aarch32-rt`.
///
/// When placed on a function like:
///
/// ```rust ignore
/// #[irq]
/// extern "C" fn foo() {
///     todo!()
/// }
/// ```
///
/// You get something like:
///
/// ```rust
/// const _: () = const { let _: extern "C" fn() = foo; };
/// #[export_name = "_irq_handler"]
/// extern "C" fn foo() {
///     todo!()
/// }
/// ```
///
/// The symbol `_irq_handler` is what the assembly code in aarch32-rt start-up code
/// will jump to, so we apply an `export_name` to your function.
///
/// In addition, your function must be `extern "C"` so it is sound to call from
/// assembly, and we do a 'const' variable assignment to verify that.
///
/// Note that most people should prefer `#[irq]` over `#[exception(Irq)]`
/// because interrupts are not usually considered to to be a form of exception.
#[proc_macro_attribute]
pub fn irq(args: TokenStream, input: TokenStream) -> TokenStream {
    handle_vector(args, input, VectorKind::Interrupt)
}

/// Note if we got `#[entry]`, `#[exception(...)]` or `#[irq]`
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum VectorKind {
    /// Corresponds to `#[entry]`
    Entry,
    /// Corresponds to `#[exception(...)]`
    Exception,
    /// Corresponds to `#[irq]`
    Interrupt,
}

/// A common routine for handling exception or interrupt functions
fn handle_vector(args: TokenStream, input: TokenStream, kind: VectorKind) -> TokenStream {
    let f = parse_macro_input!(input as ItemFn);

    if let Err(error) = check_attr_whitelist(&f.attrs, kind) {
        return error;
    }

    // we special case some exception handlers based on whether they return, or diverge
    let returns_never = match f.sig.output {
        ReturnType::Type(_, ref ty) => matches!(**ty, Type::Never(_)),
        _ => false,
    };

    let ident = f.sig.ident.clone();
    let (exception, expected_handler_signature) = match kind {
        VectorKind::Entry => {
            panic!("Don't handle #[entry] with `handle_vector`!");
        }
        VectorKind::Exception => {
            let mut args_iter = args.into_iter();
            let Some(TokenTree::Ident(exception_name)) = args_iter.next() else {
                return parse::Error::new(
                    Span::call_site(),
                    "This attribute requires the name of the exception as the first argument",
                )
                .to_compile_error()
                .into();
            };
            if args_iter.next().is_some() {
                return parse::Error::new(
                    Span::call_site(),
                    "This attribute accepts only one argument",
                )
                .to_compile_error()
                .into();
            }
            match exception_name.to_string().as_str() {
                "Undefined" if returns_never => (
                    Exception::Undefined,
                    quote!(extern "C" fn(::core::primitive::usize) -> !),
                ),
                "Undefined" => {
                    if f.sig.unsafety.is_none() {
                        return parse::Error::new(
                            Span::call_site(),
                            "Undefined handlers that return a modified PC must be unsafe",
                        )
                        .to_compile_error()
                        .into();
                    }
                    (
                        Exception::Undefined,
                        quote!(
                            unsafe extern "C" fn(
                                ::core::primitive::usize,
                            )
                                -> ::core::primitive::usize
                        ),
                    )
                }
                "PrefetchAbort" if returns_never => (
                    Exception::PrefetchAbort,
                    quote!(extern "C" fn(::core::primitive::usize) -> !),
                ),
                "PrefetchAbort" => {
                    if f.sig.unsafety.is_none() {
                        return parse::Error::new(
                            Span::call_site(),
                            "PrefetchAbort handlers that return a modified PC must be unsafe",
                        )
                        .to_compile_error()
                        .into();
                    }
                    (
                        Exception::PrefetchAbort,
                        quote!(
                            unsafe extern "C" fn(
                                ::core::primitive::usize,
                            )
                                -> ::core::primitive::usize
                        ),
                    )
                }
                "DataAbort" if returns_never => (
                    Exception::DataAbort,
                    quote!(extern "C" fn(::core::primitive::usize) -> !),
                ),
                "DataAbort" => {
                    if f.sig.unsafety.is_none() {
                        return parse::Error::new(
                            Span::call_site(),
                            "DataAbort handlers that return a modified PC must be unsafe",
                        )
                        .to_compile_error()
                        .into();
                    }
                    (
                        Exception::DataAbort,
                        quote!(
                            unsafe extern "C" fn(
                                ::core::primitive::usize,
                            )
                                -> ::core::primitive::usize
                        ),
                    )
                }
                "Irq" => (Exception::Irq, quote!(extern "C" fn())),
                "SupervisorCall" => (
                    Exception::SupervisorCall,
                    quote!(
                        extern "C" fn(
                            ::core::primitive::u32,
                            &::aarch32_rt::Frame,
                        ) -> ::core::primitive::u32
                    ),
                ),
                "HypervisorCall" => (
                    Exception::HypervisorCall,
                    quote!(
                        extern "C" fn(
                            ::core::primitive::u32,
                            &::aarch32_rt::Frame,
                        ) -> ::core::primitive::u32
                    ),
                ),
                _ => {
                    return parse::Error::new(
                        exception_name.span().into(),
                        "This is not a valid exception name",
                    )
                    .to_compile_error()
                    .into();
                }
            }
        }
        VectorKind::Interrupt => (Exception::Irq, quote!(extern "C" fn())),
    };

    let handler = match exception {
        // extern "C" fn _undefined_handler(addr: usize) -> !;
        // unsafe extern "C" fn _undefined_handler(addr: usize) -> usize;
        Exception::Undefined => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_undefined_handler"]
                #f
            )
        }
        // extern "C" fn _prefetch_abort_handler(addr: usize) -> !;
        // unsafe extern "C" fn _prefetch_abort_handler(addr: usize) -> usize;
        Exception::PrefetchAbort => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_prefetch_abort_handler"]
                #f
            )
        }
        // extern "C" fn _data_abort_handler(addr: usize) -> !;
        // unsafe extern "C" fn _data_abort_handler(addr: usize) -> usize;
        Exception::DataAbort => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_data_abort_handler"]
                #f
            )
        }
        // extern "C" fn _svc_handler(arg: u32, args: &Frame) -> u32
        Exception::SupervisorCall => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_svc_handler"]
                #f
            )
        }
        // extern "C" fn _hvc_handler(arg: u32, args: &Frame) -> u32;
        Exception::HypervisorCall => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_hvc_handler"]
                #f
            )
        }
        // extern "C" fn _irq_handler(addr: usize);
        Exception::Irq => {
            quote!(
                const _: () = const { let _: #expected_handler_signature = #ident; };
                #[export_name = "_irq_handler"]
                #f
            )
        }
    };

    quote!(
        #handler
    )
    .into()
}

/// Check whether any disallowed attributes have been applied to our entry/exception function.
fn check_attr_whitelist(attrs: &[Attribute], caller: VectorKind) -> Result<(), TokenStream> {
    let whitelist = &[
        "doc",
        "link_section",
        "cfg",
        "allow",
        "warn",
        "deny",
        "forbid",
        "cold",
        "naked",
        "expect",
    ];

    'o: for attr in attrs {
        // Also check whatever is wrapped inside `unsafe(...)`
        if attr.path().is_ident("unsafe") {
            let mut whitelisted = false;
            let _ = attr.parse_nested_meta(|meta| {
                for val in whitelist {
                    if meta.path.is_ident(val) {
                        whitelisted = true;
                    }
                }
                Ok(())
            });
            if whitelisted {
                continue 'o;
            }
        }
        for val in whitelist {
            if eq(attr, val) {
                continue 'o;
            }
        }

        #[rustfmt::skip]
        let err_str = match caller {
            VectorKind::Entry => {
                "this attribute is not allowed on an aarch32-rt entry point"
            }
            VectorKind::Exception => {
                "this attribute is not allowed on an exception handler controlled by aarch32-rt"
            }
            VectorKind::Interrupt => {
                "this attribute is not allowed on an interrupt handler controlled by aarch32-rt"
            }
        };

        return Err(parse::Error::new(attr.span(), err_str)
            .to_compile_error()
            .into());
    }

    Ok(())
}

/// Returns `true` if `attr.path` matches `name`
fn eq(attr: &Attribute, name: &str) -> bool {
    attr.style == AttrStyle::Outer && attr.path().is_ident(name)
}
