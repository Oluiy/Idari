package cli

import (
	"example.com/shop/config"
	"example.com/shop/events"
	"example.com/shop/orders"
	"example.com/shop/query"
)

func Run(svc *orders.Service, bus *events.Bus) string {
	_ = config.Default.Addr()
	_ = query.From("orders").Where("paid").Limit(10).SQL()
	bus.Publish("delivered")
	return svc.DeliverOrder("1 Main St")
}
