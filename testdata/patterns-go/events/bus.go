// Observer: `Bus` keeps a list of `Listener`s, lets them `Subscribe`, and
// `Publish` notifies every one.
package events

type Listener interface {
	OnEvent(name string)
	ListenerName() string
}

type Bus struct{ listeners []Listener }

func (b *Bus) Subscribe(l Listener) { b.listeners = append(b.listeners, l) }

func (b *Bus) Publish(name string) {
	for _, l := range b.listeners {
		l.OnEvent(name)
	}
}
