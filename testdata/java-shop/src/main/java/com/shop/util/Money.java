package com.shop.util;

public final class Money {
    private Money() {}

    public static boolean isPositive(long cents) {
        return cents > 0;
    }

    public static String unusedFormat(long cents) {
        return String.valueOf(cents);
    }
}
