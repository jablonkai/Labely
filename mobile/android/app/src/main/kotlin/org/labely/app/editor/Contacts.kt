package org.labely.app.editor

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.ContactsContract
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Organization
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredName
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import android.provider.ContactsPickerSessionContract
import androidx.activity.result.contract.ActivityResultContract
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Contacts as a data source (ADR-0055). The system contact picker grants read access to what
 * the user picks, so the app holds no contacts permission. The picked contacts become vCard
 * text for `data.attach_vcard`, the same reader as a picked `.vcf` file.
 */

/** One picked contact: the columns of a vCard data source. */
data class PickedContact(
    val name: String = "",
    val organisation: String = "",
    val street: String = "",
    val postcode: String = "",
    val city: String = "",
    val region: String = "",
    val country: String = "",
    val phone: String = "",
    val email: String = "",
)

/** Most contacts the picker lets the user select at once (the platform's maximum). */
const val MAX_PICKED_CONTACTS = 100

/**
 * The system contact picker. On Android 17 and later it is the contact picker with several
 * contacts and the address, organisation, phone and e-mail fields; before that it is
 * `ACTION_PICK` of one postal address, which grants that address and the contact's name.
 */
class PickContacts : ActivityResultContract<Unit, Uri?>() {
    override fun createIntent(context: Context, input: Unit): Intent =
        if (Build.VERSION.SDK_INT >= 37) {
            Intent(ContactsPickerSessionContract.ACTION_PICK_CONTACTS).apply {
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                putExtra(ContactsPickerSessionContract.EXTRA_PICK_CONTACTS_SELECTION_LIMIT, MAX_PICKED_CONTACTS)
                putStringArrayListExtra(
                    ContactsPickerSessionContract.EXTRA_PICK_CONTACTS_REQUESTED_DATA_FIELDS,
                    arrayListOf(
                        StructuredPostal.CONTENT_ITEM_TYPE,
                        Organization.CONTENT_ITEM_TYPE,
                        Phone.CONTENT_ITEM_TYPE,
                        Email.CONTENT_ITEM_TYPE,
                    ),
                )
                putExtra(ContactsPickerSessionContract.EXTRA_PICK_CONTACTS_MATCH_ALL_DATA_FIELDS, false)
            }
        } else {
            Intent(Intent.ACTION_PICK).setType(StructuredPostal.CONTENT_TYPE)
        }

    override fun parseResult(resultCode: Int, intent: Intent?): Uri? =
        if (resultCode == Activity.RESULT_OK) intent?.data else null
}

/** One row of `ContactsContract.Data` as the picker returns it: the contact, the kind and DATA1…DATA10. */
data class ContactRow(val key: String, val name: String, val mime: String, val data: List<String>) {
    fun d(i: Int): String = data.getOrNull(i - 1).orEmpty().trim()
}

private val PROJECTION = arrayOf(
    ContactsContract.Data.LOOKUP_KEY,
    ContactsContract.Data.DISPLAY_NAME_PRIMARY,
    ContactsContract.Data.MIMETYPE,
) + (1..10).map { "data$it" }

/** Read the rows the picker granted at [uri]; the grant is temporary, so read them at once. */
suspend fun readPickedContacts(context: Context, uri: Uri): List<PickedContact> = withContext(Dispatchers.IO) {
    val rows = mutableListOf<ContactRow>()
    context.contentResolver.query(uri, PROJECTION, null, null, null)?.use { c ->
        val idx = PROJECTION.map { c.getColumnIndex(it) }
        fun col(i: Int) = idx[i].takeIf { it >= 0 }?.let { c.getString(it) }.orEmpty()
        while (c.moveToNext()) {
            rows += ContactRow(col(0), col(1), col(2), (3 until PROJECTION.size).map(::col))
        }
    }
    contactsFromRows(rows)
}

/**
 * Group Data rows by contact, in the order they come. The first address, organisation, phone
 * and e-mail of a contact are used; a street and a PO box are lines of the street.
 */
fun contactsFromRows(rows: List<ContactRow>): List<PickedContact> {
    val byKey = LinkedHashMap<String, PickedContact>()
    rows.forEachIndexed { i, r ->
        val key = r.key.ifEmpty { "#$i" }
        var c = byKey[key] ?: PickedContact(name = r.name.trim())
        if (c.name.isEmpty()) c = c.copy(name = r.name.trim())
        c = when (r.mime) {
            StructuredName.CONTENT_ITEM_TYPE -> if (c.name.isEmpty()) c.copy(name = r.d(1)) else c
            StructuredPostal.CONTENT_ITEM_TYPE -> if (c.street + c.city + c.postcode + c.region + c.country != "") c else {
                // STREET, POBOX, CITY, REGION, POSTCODE, COUNTRY; FORMATTED_ADDRESS when unstructured.
                val structured = listOf(r.d(4), r.d(5), r.d(7), r.d(8), r.d(9), r.d(10)).any { it.isNotEmpty() }
                c.copy(
                    street = if (structured) listOf(r.d(4), r.d(5)).filter { it.isNotEmpty() }.joinToString("\n") else r.d(1),
                    city = r.d(7),
                    region = r.d(8),
                    postcode = r.d(9),
                    country = r.d(10),
                )
            }
            // COMPANY, DEPARTMENT.
            Organization.CONTENT_ITEM_TYPE -> if (c.organisation.isNotEmpty()) c else c.copy(organisation = listOf(r.d(1), r.d(5)).filter { it.isNotEmpty() }.joinToString(", "))
            Phone.CONTENT_ITEM_TYPE -> if (c.phone.isNotEmpty()) c else c.copy(phone = r.d(1))
            Email.CONTENT_ITEM_TYPE -> if (c.email.isNotEmpty()) c else c.copy(email = r.d(1))
            else -> c
        }
        byKey[key] = c
    }
    return byKey.values.toList()
}

/** The contacts as vCard 3.0 text, one card each, for `data.attach_vcard`. */
fun contactsToVcard(contacts: List<PickedContact>): String = buildString {
    for (c in contacts) {
        append("BEGIN:VCARD\r\nVERSION:3.0\r\n")
        append("FN:").append(vcardEscape(c.name)).append("\r\n")
        if (c.organisation.isNotEmpty()) append("ORG:").append(vcardEscape(c.organisation)).append("\r\n")
        if (listOf(c.street, c.postcode, c.city, c.region, c.country).any { it.isNotEmpty() }) {
            append("ADR:;;")
            append(listOf(c.street, c.city, c.region, c.postcode, c.country).joinToString(";") { vcardEscape(it) })
            append("\r\n")
        }
        if (c.phone.isNotEmpty()) append("TEL:").append(vcardEscape(c.phone)).append("\r\n")
        if (c.email.isNotEmpty()) append("EMAIL:").append(vcardEscape(c.email)).append("\r\n")
        append("END:VCARD\r\n")
    }
}

/** A vCard text value: `\`, `;`, `,` and line breaks escaped (RFC 6350 §3.4). */
fun vcardEscape(s: String): String = buildString {
    for (ch in s.replace("\r\n", "\n").replace('\r', '\n')) {
        when (ch) {
            '\\' -> append("\\\\")
            ';' -> append("\\;")
            ',' -> append("\\,")
            '\n' -> append("\\n")
            else -> append(ch)
        }
    }
}
