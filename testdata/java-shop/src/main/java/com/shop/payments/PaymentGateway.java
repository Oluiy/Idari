package com.shop.payments;

public interface PaymentGateway {
    boolean charge(long cents);
}
