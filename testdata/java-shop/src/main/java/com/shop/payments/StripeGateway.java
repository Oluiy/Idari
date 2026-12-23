package com.shop.payments;

import com.shop.util.Money;

public class StripeGateway implements PaymentGateway {
    @Override
    public boolean charge(long cents) {
        return Money.isPositive(cents);
    }
}
