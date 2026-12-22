package api

import "example.com/shop/orders"

func HandleCheckout(svc *orders.Service) bool { return svc.PlaceOrder("sku-1") }
