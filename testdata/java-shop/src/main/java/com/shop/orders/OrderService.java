package com.shop.orders;

import com.shop.payments.PaymentGateway;

public class OrderService {
    private final PaymentGateway gateway;

    public OrderService(PaymentGateway gateway) {
        this.gateway = gateway;
    }

    public boolean place(long cents) {
        return gateway.charge(cents);
    }
}
