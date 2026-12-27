package dev.clipsync

import org.junit.Assert.assertEquals
import org.junit.Test

class OtpTest {
    @Test fun codes() {
        for ((sms, code) in listOf(
            "Your verification code is 482913" to "482913",
            "G-482913 is your Google verification code." to "482913",
            "123 456 is your Instagram code. Don't share it." to "123456",
            "Your WhatsApp code: 123-456\nDon't share this code" to "123456",
            "Use 7741 to verify your account. Expires in 10 minutes." to "7741",
            "Your code is 1234.\n\n@example.com #1234" to "1234",
            "Security code K7P2QX. Do not share." to "K7P2QX",
            "PIN: 0042" to "0042",
            "$250.00 purchase on card ending in 9921. One-time passcode 553012" to "553012",
            "2026 Tax Portal: your login code is 90210" to "90210",
            "Never share this code. Call 800-555-0199 for help. Code: 664201" to "664201",
            "Never share this code. Call 800 555 0199 for help. Your code is 664201" to "664201",
            "Su código de verificación es 339201" to "339201",
            "【App】验证码：829104，5分钟内有效" to "829104",
            "Ihr Bestätigungscode lautet 112233" to "112233",
        )) assertEquals(sms, code, Otp.find(sms))
    }

    @Test fun notCodes() {
        for (sms in listOf(
            "See you at 1830, table 4021",
            "Use code SAVE20 for 20% off!",
            "Your order 482913 has shipped",
            "Your card ending in 9921 was charged. Confirm at the app.",
            "Call 800-555-0199 to confirm your appointment",
            "Payment of $1234 confirmed",
            "Confirm your visit on 12/04/2026",
            "",
        )) assertEquals(sms, null, Otp.find(sms))
    }
}
