// Every function and type here is used, in one of the five ways a
// real-repo run (ai-cost-guard) wrongly reported as dead. Only `unused`
// is genuinely dead.
package app

import "database/sql"

// Used through an interface: `h.Cache.Set(...)`.
type Cache interface {
	Get(key string) (string, bool)
	Set(key, value string)
}

type memCache struct{ m map[string]string }

func (c *memCache) Get(key string) (string, bool) { v, ok := c.m[key]; return v, ok }
func (c *memCache) Set(key, value string)         { c.m[key] = value }

type redisCache struct{ url string }

func (c *redisCache) Get(key string) (string, bool) { return "", false }
func (c *redisCache) Set(key, value string)         {}

// Used only in declarations: a struct field and a `var`.
type RouteConfig struct{ Path string }
type chatRequest struct{ Model string }

type Store struct{}

// Called through a struct field: `h.Store.TopExpensive()`.
func (s *Store) TopExpensive() []string { return nil }

// The project's own Close. `rows.Close()` below closes a *database* result
// set and must never be attributed to it.
func (s *Store) Close() {}

func (s *Store) Recent(db *sql.DB) {
	rows, _ := db.Query("SELECT 1")
	defer rows.Close()
}

type Handler struct {
	Cache  Cache
	Store  *Store
	Routes RouteConfig
}

// Called on another call's result: `New().WithSettings().Register()`.
type Builder struct{}

func New() *Builder                    { return &Builder{} }
func (b *Builder) WithSettings() *Builder { return b }
func (b *Builder) Register()            {}

func fmtDay(n int) string  { return "day" }
func fmtHour(n int) string { return "hour" }

func pick(daily bool) func(int) string {
	// Passed as a value, not called.
	if daily {
		return fmtDay
	}
	return fmtHour
}

func NewCache(redis bool) Cache {
	if redis {
		return &redisCache{url: "redis://"}
	}
	return &memCache{m: map[string]string{}}
}

func (h *Handler) Serve() {
	var req chatRequest
	_ = req
	h.Cache.Set("k", "v")
	if v, ok := h.Cache.Get("k"); ok {
		_ = v
	}
	_ = h.Store.TopExpensive()
	h.Store.Recent(nil)
	h.Store.Close()
	New().WithSettings().Register()
	_ = pick(true)
}

func main() {
	h := &Handler{Cache: NewCache(false), Store: &Store{}}
	h.Serve()
}

func unused() {}
