//! Tests for `lang/csharp/projects.rs`.

use super::{join, references};

#[test]
fn project_references_are_read_and_joined() {
    let xml = r#"<ItemGroup>
            <ProjectReference Include="..\Svc.Domain\Svc.Domain.csproj" />
            <ProjectReference Include="../Shared/Shared.csproj"/>
        </ItemGroup>"#;
    assert_eq!(
        references(xml),
        ["../Svc.Domain/Svc.Domain.csproj", "../Shared/Shared.csproj"]
    );
    assert_eq!(
        join("svc/Svc.Api/", "../Svc.Domain/Svc.Domain.csproj"),
        "svc/Svc.Domain/Svc.Domain.csproj"
    );
}
