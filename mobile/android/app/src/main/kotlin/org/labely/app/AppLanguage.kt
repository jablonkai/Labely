package org.labely.app

import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.os.LocaleList
import androidx.core.content.edit
import java.util.Locale

/**
 * The app's own UI language, picked in Settings. `null` follows the system. On Android 13+ it
 * is the system's per-app language (LocaleManager), so Settings → Apps shows the same choice;
 * before that it is stored here and applied to each activity's context.
 */
object AppLanguage {
    /** The locales with translated resources, by BCP 47 tag, and each one's own name. */
    val ALL: List<Pair<String, String>> =
        listOf(
            "en" to "English",
            "de" to "Deutsch",
            "es" to "Español",
            "fr" to "Français",
            "hu" to "Magyar",
            "it" to "Italiano",
            "nl" to "Nederlands",
            "pl" to "Polski",
            "pt-BR" to "Português (Brasil)",
            "ru" to "Русский",
        )

    private const val PREFS = "labely"
    private const val KEY = "lang"

    /** The picked language tag, or `null` for the system language. */
    fun current(context: Context): String? {
        val tag =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                context.getSystemService(LocaleManager::class.java)?.applicationLocales?.takeIf { !it.isEmpty }?.get(0)?.toLanguageTag()
            } else {
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null)
            } ?: return null
        // `pt-BR` and `pt` both mean the Brazilian translation; match on the language otherwise.
        return ALL.firstOrNull { it.first.equals(tag, ignoreCase = true) }?.first
            ?: ALL.firstOrNull { it.first.substringBefore('-') == tag.substringBefore('-') }?.first
    }

    /** Switch to [tag] (`null`: the system language); the activity is recreated in it. */
    fun set(activity: Activity, tag: String?) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // The system recreates the activity itself.
            activity.getSystemService(LocaleManager::class.java)?.applicationLocales =
                tag?.let { LocaleList.forLanguageTags(it) } ?: LocaleList.getEmptyLocaleList()
        } else {
            activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, tag) }
            activity.recreate()
        }
    }

    /** [base] in the picked language, before Android 13; from 13 on the system does this. */
    fun wrap(base: Context): Context {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) return base
        val tag = current(base) ?: return base
        val config = Configuration(base.resources.configuration)
        config.setLocales(LocaleList(Locale.forLanguageTag(tag)))
        return base.createConfigurationContext(config)
    }
}
