// Lazy Singleton: `Pool` is created once, on first call to `Shared`.
package config

import "sync"

type Pool struct{ size int }

func (p *Pool) Size() int { return p.size }

var (
	pool     *Pool
	poolOnce sync.Once
)

func Shared() *Pool {
	poolOnce.Do(func() { pool = &Pool{size: 4} })
	return pool
}
