Fixture for `index::fixture_tests` (.NET cases from a real multi-service repo):
two projects each defining `IEntity`/`PaymentService` (must never be matched
across services), calls through an injected field and a Hangfire lambda,
properties, DI registration + middleware, a route, a CRLF file, and an EF
migration (generated: must be skipped).
