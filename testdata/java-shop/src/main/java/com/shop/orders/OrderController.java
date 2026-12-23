package com.shop.orders;

@RestController
@RequestMapping("/api/orders")
public class OrderController {
    private final OrderService orders;

    public OrderController(OrderService orders) {
        this.orders = orders;
    }

    @PostMapping
    public boolean create(long cents) {
        return orders.place(cents);
    }
}
