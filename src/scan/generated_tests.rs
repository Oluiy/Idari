//! Tests for `scan/generated.rs`.

use super::is_generated;

#[test]
fn migrations_designers_and_build_output_are_generated() {
    for p in [
        "svc/Data/Migrations/20240101_Init.cs",
        "svc/Data/Migrations/AppDbContextModelSnapshot.cs",
        "svc/Forms/Main.Designer.cs",
        "svc/obj/Debug/net8.0/App.AssemblyInfo.cs",
        "api/types.pb.go",
        "backend/alembic/versions/f1c6a2d9b8e3_add_sources.py",
        "shop/orders/migrations/0001_initial.py",
    ] {
        assert!(is_generated(p), "{p}");
    }
    for p in [
        "svc/Services/MigrationService.cs",
        "svc/Program.cs",
        "bin.go",
    ] {
        assert!(!is_generated(p), "{p}");
    }
}
