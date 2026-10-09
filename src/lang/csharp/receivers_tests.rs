//! Tests for `lang/csharp/receivers.rs`.

use crate::lang::{extractor_for, Lang};

fn call_chains(src: &str) -> Vec<String> {
    let ex = extractor_for(Lang::CSharp).unwrap();
    let tree = ex.parse(src, "a/Svc.cs").unwrap();
    ex.references(&tree, src, "a/Svc.cs")
        .into_iter()
        .map(|r| r.chain.join("."))
        .collect()
}

#[test]
fn injected_fields_parameters_and_lambdas_are_typed() {
    let src = "class Svc {\n\
                   private readonly IPaymentService _payments;\n\
                   public ILogger<Svc>? Log { get; }\n\
                   void Run(IAudit audit) {\n\
                     _payments.Pay(1);\n\
                     this._payments.Refund(2);\n\
                     audit.Record();\n\
                     Log.Info();\n\
                     BackgroundJob.Enqueue<IJobs>(j => j.Nightly());\n\
                     unknown.Call();\n\
                   }\n}\n";
    let chains = call_chains(src);
    for want in [
        "IPaymentService.Pay",
        "IPaymentService.Refund",
        "IAudit.Record",
        "ILogger.Info",
        "IJobs.Nightly",
        "unknown.Call",
    ] {
        assert!(chains.contains(&want.to_string()), "{want} in {chains:?}");
    }
}
