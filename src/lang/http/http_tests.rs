//! Tests for `lang/http/`.

use super::{extract, HttpCall, HttpFacts, RouteDef};
use crate::lang::{extractor_for, Lang};

fn facts(lang: Lang, file: &str, src: &str) -> HttpFacts {
    let ex = extractor_for(lang).unwrap();
    let tree = ex.parse(src, file).unwrap();
    let defs = ex.definitions(&tree, src, file);
    extract(lang, &tree, src, &defs)
}

fn route(handler: &str, method: Option<&str>, path: &str) -> (String, Option<String>, String) {
    (handler.into(), method.map(Into::into), path.into())
}

fn routes(f: &HttpFacts) -> Vec<(String, Option<String>, String)> {
    f.routes
        .iter()
        .map(
            |RouteDef {
                 handler,
                 method,
                 path,
                 ..
             }| (handler.clone(), method.clone(), path.clone()),
        )
        .collect()
}

fn calls(f: &HttpFacts) -> Vec<(String, Option<String>, String)> {
    f.calls
        .iter()
        .map(
            |HttpCall {
                 caller,
                 method,
                 path,
                 ..
             }| (caller.clone(), method.clone(), path.clone()),
        )
        .collect()
}

#[test]
fn aspnet_controller_routes_apply_the_class_prefix() {
    let src = r#"
namespace Shop.Api {
    [ApiController]
    [Route("api/[controller]")]
    public class SalesController : ControllerBase {
        [HttpGet]
        public IActionResult List() { return Ok(); }

        [HttpGet("{id}")]
        public IActionResult Get(int id) { return Ok(); }

        [HttpPost("/health")]
        public IActionResult Health() { return Ok(); }
    }
}
"#;
    let got = routes(&facts(Lang::CSharp, "SalesController.cs", src));
    assert!(
        got.contains(&route("SalesController.List", Some("GET"), "api/Sales")),
        "{got:?}"
    );
    assert!(
        got.contains(&route("SalesController.Get", Some("GET"), "api/Sales/{}")),
        "{got:?}"
    );
    assert!(
        got.contains(&route("SalesController.Health", Some("POST"), "/health")),
        "{got:?}"
    );
}

#[test]
fn fastapi_router_prefix_is_prepended() {
    let src = r#"
from fastapi import APIRouter
router = APIRouter(prefix="/api/clients")

@router.get("/{client_id}")
def read_client(client_id: int):
    return {}

@router.post("", response_model=Client)
def create_client(payload: dict):
    return payload.get("name")
"#;
    let f = facts(Lang::Python, "clients.py", src);
    assert!(
        f.calls.is_empty(),
        "a decorator is not a request: {:?}",
        f.calls
    );
    assert_eq!(f.routes.len(), 2, "{:?}", f.routes);
    let got = routes(&f);
    assert!(
        got.contains(&route("read_client", Some("GET"), "/api/clients/{}")),
        "{got:?}"
    );
    assert!(
        got.contains(&route("create_client", Some("POST"), "/api/clients")),
        "{got:?}"
    );
}

#[test]
fn express_registrations_are_routes_not_calls() {
    let src = r#"
function listSales(req, res) {}
app.get("/api/sales", listSales);
router.post("/api/sales", (req, res) => {});
"#;
    let f = facts(Lang::JavaScript, "server.js", src);
    let got = routes(&f);
    assert!(
        got.contains(&route("listSales", Some("GET"), "/api/sales")),
        "{got:?}"
    );
    assert!(
        got.contains(&route("", Some("POST"), "/api/sales")),
        "{got:?}"
    );
    assert!(f.calls.is_empty(), "{:?}", f.calls);
}

#[test]
fn frontend_calls_read_method_and_url_pattern() {
    let src = r#"
async function loadSales(id) {
    await fetch("/api/sales");
    await fetch(`${API}/sales/${id}`, { method: "DELETE" });
    await axios.post("/api/clients", body);
    await apiFetch(`/api/clients/${id}`);
    console.log("/not/a/call");
}
"#;
    let got = calls(&facts(Lang::JavaScript, "app.js", src));
    let expect = [
        route("loadSales", Some("GET"), "/api/sales"),
        route("loadSales", Some("DELETE"), "{}/sales/{}"),
        route("loadSales", Some("POST"), "/api/clients"),
        route("loadSales", Some("GET"), "/api/clients/{}"),
    ];
    for e in &expect {
        assert!(got.contains(e), "missing {e:?} in {got:?}");
    }
    assert_eq!(got.len(), expect.len(), "{got:?}");
}

#[test]
fn axum_routes_read_the_verb_from_the_wrapper() {
    let src = r#"
async fn api_map() {}
fn router() -> Router {
    Router::new()
        .route("/api/map", get(api_map))
        .route("/api/explain/{name}", post(handlers::explain))
}
"#;
    let got = routes(&facts(Lang::Rust, "web.rs", src));
    assert_eq!(
        got,
        vec![
            route("api_map", Some("GET"), "/api/map"),
            route("handlers.explain", Some("POST"), "/api/explain/{}"),
        ]
    );
}

#[test]
fn spring_controller_routes_apply_the_class_mapping() {
    let src = r#"
@RestController
@RequestMapping("/api/orders")
public class OrderController {
    @GetMapping("/{id}")
    public Order get(@PathVariable long id) { return null; }

    @PostMapping
    public Order create(@RequestBody Order o) { return o; }
}
"#;
    let got = routes(&facts(Lang::Java, "OrderController.java", src));
    assert!(
        got.contains(&route("OrderController.get", Some("GET"), "/api/orders/{}")),
        "{got:?}"
    );
    assert!(
        got.contains(&route(
            "OrderController.create",
            Some("POST"),
            "/api/orders"
        )),
        "{got:?}"
    );
}

#[test]
fn nestjs_controller_routes_and_typescript_calls() {
    let src = r#"
@Controller("users")
export class UsersController {
    @Get(":id")
    findOne(id: string) { return id; }
}

export async function loadUser(id: string) {
    return fetch(`/users/${id}`);
}
"#;
    let f = facts(Lang::TypeScript, "users.ts", src);
    let got = routes(&f);
    assert!(
        got.contains(&route("UsersController.findOne", Some("GET"), "users/:id")),
        "{got:?}"
    );
    assert_eq!(calls(&f), vec![route("loadUser", Some("GET"), "/users/{}")]);
}

#[test]
fn go_handlers_register_with_net_http_and_gin() {
    let src = r#"
package main

func listItems(w http.ResponseWriter, r *http.Request) {}
func getItem(c *gin.Context) {}

func main() {
    http.HandleFunc("/items", listItems)
    r := gin.Default()
    r.GET("/items/:id", getItem)
}
"#;
    let got = routes(&facts(Lang::Go, "main.go", src));
    assert!(got.contains(&route("listItems", None, "/items")), "{got:?}");
    assert!(
        got.contains(&route("getItem", Some("GET"), "/items/:id")),
        "{got:?}"
    );
}
