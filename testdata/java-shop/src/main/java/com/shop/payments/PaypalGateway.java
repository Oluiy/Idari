package com.shop.payments;

public class PaypalGateway implements PaymentGateway {
    @Override
    public boolean charge(long cents) {
        return cents > 0;
    }
}
