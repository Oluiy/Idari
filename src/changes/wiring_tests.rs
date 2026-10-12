//! Tests for `changes/wiring.rs`.

use super::compare;

#[test]
fn registrations_and_middleware_order_are_compared() {
    let old = "var b = WebApplication.CreateBuilder(args);\n\
               b.Services.AddScoped<IFoo, Foo>();\n\
               var app = b.Build();\n\
               app.UseRateLimiter();\n\
               app.UseCors(\"web\");\n\
               // app.UseDebug();\n\
               app.MapControllers();\n";
    let new = "var b = WebApplication.CreateBuilder(args);\n\
               b.Services.AddScoped<IFoo, Foo>();\n\
               b.Services.AddScoped<IAdminService, AdminService>();\n\
               var app = b.Build();\n\
               app.UseCors(\"web\");\n\
               app.UseRateLimiter();\n\
               app.MapControllers();\n";
    let c = compare("Program.cs", old, new).expect("a change");
    assert_eq!(
        c.added,
        ["b.Services.AddScoped<IAdminService, AdminService>();"]
    );
    assert!(c.removed.is_empty());
    assert_eq!(
        c.reordered,
        Some((
            vec!["UseRateLimiter".to_string(), "UseCors".to_string()],
            vec!["UseCors".to_string(), "UseRateLimiter".to_string()]
        ))
    );
    assert!(compare("Program.cs", old, old).is_none());
}
