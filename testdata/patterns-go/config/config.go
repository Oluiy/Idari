// Singleton: `Config` is created in exactly one place, the package-level
// `Default` everyone shares.
package config

type Config struct{ Port int }

func (c *Config) Addr() string { return ":80" }

var Default = &Config{Port: 80}
