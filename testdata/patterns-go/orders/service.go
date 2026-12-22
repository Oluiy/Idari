// Facade: one front for three subsystems. Clients (api, cli) call only
// this, never inventory/billing/shipping directly.
package orders

import (
	"example.com/shop/billing"
	"example.com/shop/inventory"
	"example.com/shop/shipping"
)

type Service struct{}

func (s *Service) PlaceOrder(sku string) bool {
	return inventory.Reserve(sku) && billing.Charge(1) == nil
}

func (s *Service) PayOrder(amount int) error { return billing.Charge(amount) }

func (s *Service) DeliverOrder(address string) string { return shipping.Ship(address) }
