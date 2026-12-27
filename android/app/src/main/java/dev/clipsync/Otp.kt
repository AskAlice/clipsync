package dev.clipsync

/** Finds the login code in a text message, or null if it doesn't look like one. */
object Otp {
    private const val STRONG = "verif|otp\\b|one[- ]?time|passcode|2fa|two[- ]factor|security code|log[- ]?in|sign[- ]?in|authenticat|confirm"
    private val strong = Regex(STRONG, RegexOption.IGNORE_CASE)
    private val keyword = Regex(
        "$STRONG|\\bcode\\b|\\bpin\\b|c[oó]digo|codice|\\bkode\\b|bestätigungscode|sicherheitscode|\\bcod\\b|код|验证码|驗證碼|校验码|認証|인증",
        RegexOption.IGNORE_CASE,
    )
    // "@example.com #123456", the format websites use for autofill.
    private val webOtp = Regex("(?m)^@\\S+ #([A-Za-z0-9-]{4,10})\\s*$")
    // Not part of a longer number, price, date, phone number or link.
    private val candidate = Regex(
        "(?<![\\p{L}\\d$€£¥₹.,:/+*=_-])(?:[A-Z]{1,3}-)?" +
            "(\\d{3}[ -]\\d{3}|\\d{4,8}|(?=[A-Z]*\\d)(?=\\d*[A-Z])[A-Z\\d]{5,8})" +
            "(?![A-Za-z\\d%_]|[.,:/-]\\d| \\d{4})",
    )
    private val notACode = Regex("(ending( in| with)?|card|account|acct|a/c|order|call|text|ref)[ :#.x*]*$", RegexOption.IGNORE_CASE)
    private val year = Regex("(19|20)\\d\\d")

    fun find(sms: String): String? {
        webOtp.find(sms)?.let { return it.groupValues[1] }
        val keys = keyword.findAll(sms).map { it.range }.toList()
        if (keys.isEmpty()) return null
        val lettersOk = strong.containsMatchIn(sms) // otherwise "use code SAVE20" matches
        return candidate.findAll(sms)
            .filter { !notACode.containsMatchIn(sms.substring(0, it.range.first)) }
            .filter { lettersOk || it.groupValues[1].none(Char::isLetter) }
            .minByOrNull { m ->
                val gap = keys.minOf { k -> maxOf(m.range.first - k.last, k.first - m.range.last, 0) }
                gap + if (year.matches(m.groupValues[1])) 1000 else 0
            }
            ?.groupValues?.get(1)?.filter(Char::isLetterOrDigit)
    }
}
