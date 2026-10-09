//! Tests for `lang/csharp/mod.rs`.

use super::{declared_namespace, module_path_for};

#[test]
fn starts_at_the_project_folder() {
    // The real-world shape found dogfooding against a .NET monorepo:
    // `backend/<Service>/src/<Service>.<Layer>/...`. The project folder
    // is the root namespace, so everything above it is dropped.
    assert_eq!(
            module_path_for("backend/BusinessTransactionService/src/BusinessTransactionService.Application/Dtos/AdminSaleDetailsDto.cs"),
            "BusinessTransactionService.Application.Dtos"
        );
    assert_eq!(
        module_path_for("backend/IdentityService/IdentityService.Api/Program.cs"),
        "IdentityService.Api"
    );
}

#[test]
fn plain_layout_is_unaffected() {
    assert_eq!(
        module_path_for("Example/Models/Animal.cs"),
        "Example.Models"
    );
    assert_eq!(module_path_for("Program.cs"), "");
}

#[test]
fn genuinely_repeated_sibling_directory_is_not_collapsed() {
    // Two DISTINCT directories that both happen to be named "Foo" (no
    // dot involved) are not the ".NET layer-naming" pattern this fix
    // targets — collapsing them would silently lose a real path
    // segment, so this must NOT dedupe.
    assert_eq!(module_path_for("Foo/Foo/Bar.cs"), "Foo.Foo");
}

#[test]
fn block_file_scoped_and_nested_namespaces() {
    assert_eq!(
        declared_namespace("using X;\nnamespace A.B\n{\n class C {}\n}\n").as_deref(),
        Some("A.B")
    );
    assert_eq!(
        declared_namespace("// namespace Fake\nnamespace A.B;\nclass C {}\n").as_deref(),
        Some("A.B")
    );
    assert_eq!(
        declared_namespace("namespace A\n{\n  namespace B\n  {\n  }\n}\n").as_deref(),
        Some("A.B")
    );
    assert_eq!(declared_namespace("var app = Build();\n"), None);
}
