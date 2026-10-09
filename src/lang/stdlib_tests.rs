//! Tests for `lang/stdlib.rs`.

use super::is_standard_library as std_lib;
use crate::lang::Lang;

#[test]
fn builtins_are_not_dependencies() {
    assert!(std_lib(Lang::TypeScript, "node:url"));
    assert!(std_lib(Lang::TypeScript, "fs/promises"));
    assert!(!std_lib(Lang::TypeScript, "express"));
    assert!(std_lib(Lang::Python, "os.path"));
    assert!(!std_lib(Lang::Python, "requests"));
    assert!(std_lib(Lang::Go, "net/http"));
    assert!(!std_lib(Lang::Go, "github.com/gofiber/fiber/v2"));
    assert!(std_lib(Lang::Rust, "std::process"));
    assert!(!std_lib(Lang::Rust, "serde"));
}
