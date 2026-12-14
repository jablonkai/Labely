import Contacts
import Foundation

/// One contact picked with the system contact picker, as the columns of a vCard data source
/// (ADR-0055). The picker needs no contacts permission; the picked contacts go to the engine as
/// vCard text for `data.attach_vcard`, the same reader as a picked .vcf file. Android builds the
/// same text from its picker (`PickedContact` in `Contacts.kt`).
public struct ContactCard: Equatable, Sendable {
    public var name = ""
    public var organisation = ""
    public var street = ""
    public var postcode = ""
    public var city = ""
    public var region = ""
    public var country = ""
    public var phone = ""
    public var email = ""

    public init(
        name: String = "", organisation: String = "", street: String = "", postcode: String = "", city: String = "",
        region: String = "", country: String = "", phone: String = "", email: String = ""
    ) {
        self.name = name
        self.organisation = organisation
        self.street = street
        self.postcode = postcode
        self.city = city
        self.region = region
        self.country = country
        self.phone = phone
        self.email = email
    }

    /// The first address, phone and e-mail of `contact`; keys the picker did not fetch are left
    /// empty rather than read (reading one raises).
    public init(_ contact: CNContact) {
        func has(_ key: String) -> Bool { contact.isKeyAvailable(key) }
        // Prefix, given, middle, family, suffix: the order of the engine's reader for `N`.
        let parts = [
            has(CNContactNamePrefixKey) ? contact.namePrefix : "",
            has(CNContactGivenNameKey) ? contact.givenName : "",
            has(CNContactMiddleNameKey) ? contact.middleName : "",
            has(CNContactFamilyNameKey) ? contact.familyName : "",
            has(CNContactNameSuffixKey) ? contact.nameSuffix : "",
        ]
        name = parts.filter { !$0.isEmpty }.joined(separator: " ")
        if has(CNContactOrganizationNameKey) {
            let department = has(CNContactDepartmentNameKey) ? contact.departmentName : ""
            organisation = [contact.organizationName, department].filter { !$0.isEmpty }.joined(separator: ", ")
        }
        if has(CNContactPostalAddressesKey), let a = contact.postalAddresses.first?.value {
            street = a.street
            postcode = a.postalCode
            city = a.city
            region = a.state
            country = a.country
        }
        if has(CNContactPhoneNumbersKey), let p = contact.phoneNumbers.first?.value { phone = p.stringValue }
        if has(CNContactEmailAddressesKey), let e = contact.emailAddresses.first?.value { email = e as String }
    }

    /// The contacts as vCard 3.0 text, one card each.
    public static func vcard(_ contacts: [ContactCard]) -> String {
        var out = ""
        for c in contacts {
            out += "BEGIN:VCARD\r\nVERSION:3.0\r\n"
            out += "FN:\(escape(c.name))\r\n"
            if !c.organisation.isEmpty { out += "ORG:\(escape(c.organisation))\r\n" }
            if ![c.street, c.postcode, c.city, c.region, c.country].allSatisfy(\.isEmpty) {
                out += "ADR:;;" + [c.street, c.city, c.region, c.postcode, c.country].map(escape).joined(separator: ";") + "\r\n"
            }
            if !c.phone.isEmpty { out += "TEL:\(escape(c.phone))\r\n" }
            if !c.email.isEmpty { out += "EMAIL:\(escape(c.email))\r\n" }
            out += "END:VCARD\r\n"
        }
        return out
    }

    /// A vCard text value: `\`, `;`, `,` and line breaks escaped (RFC 6350 §3.4).
    public static func escape(_ s: String) -> String {
        var out = ""
        for ch in s {
            switch ch {
            case "\\": out += "\\\\"
            case ";": out += "\\;"
            case ",": out += "\\,"
            case "\n", "\r\n", "\r": out += "\\n"
            default: out.append(ch)
            }
        }
        return out
    }
}
