// Adapter: `SlackAdapter` makes a Slack client fit `Sender` by forwarding
// every method to its `client` field.
package notify

import "github.com/slack-go/slack"

type Sender interface {
	Send(msg string) error
	Close() error
}

type SlackAdapter struct{ client *slack.Client }

func (s *SlackAdapter) Send(msg string) error { return s.client.PostMessage(msg) }

func (s *SlackAdapter) Close() error { return s.client.Disconnect() }
