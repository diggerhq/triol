// SPDX-License-Identifier: Apache-2.0
//! Offline issuer CRL observations only. No network, trust store or approval.
use super::{select, SHA256_RSA};
use crate::{parse_cms, signed_data, Oid, Signature, DATA};
use der::{Decode, Encode};
use openssl::x509::{CrlStatus, X509Crl, X509};
use x509_cert::{
    crl::CertificateList,
    ext::pkix::{AuthorityKeyIdentifier, CrlNumber, CrlReason},
    Version,
};

#[derive(Debug, PartialEq, Eq)]
pub enum EvidenceError {
    Missing,
    InvalidChain,
    Malformed,
    WrongIssuer,
    BadSignature,
    UnsupportedScope,
    NotCurrent,
    UnsupportedAlgorithm,
    Revoked,
}

/// An absence on the root list says nothing about the leaf. This type
/// deliberately has no "good" verdict for the whole path.
#[derive(Debug, PartialEq, Eq)]
pub struct G2NotListed {
    pub this_update: u64,
    pub next_update: u64,
}

/// Check only the G2 issuer's direct root CRL at a supplied Unix second.
/// The leaf has no CRL distribution point. It needs separate OCSP evidence.
/// This does not verify the application, CMS signature or timestamp.
pub fn check_g2(
    signature: &Signature<'_>,
    root_crl: &[u8],
    at: u64,
) -> Result<G2NotListed, EvidenceError> {
    use EvidenceError::InvalidChain;
    let cms = parse_cms(signature.cms.ok_or(InvalidChain)?).ok_or(InvalidChain)?;
    let data = signed_data(&cms, DATA).ok_or(InvalidChain)?;
    let path = select(&data).map_err(|_| InvalidChain)?;
    path.check(signature.cd.team_id.ok_or(InvalidChain)?, at)
        .map_err(|_| InvalidChain)?;
    let load = |cert: &x509_cert::Certificate| {
        X509::from_der(&cert.to_der().map_err(|_| InvalidChain)?).map_err(|_| InvalidChain)
    };
    direct_crl(&load(path.root)?, &load(path.issuer)?, root_crl, at)
}

// Only complete, directly issued lists. Reject delta, indirect, partitioned,
// reason-limited and unrecognized extensions instead of inferring coverage.
fn scope(list: &CertificateList, issuer: &X509) -> Result<(), EvidenceError> {
    use EvidenceError::{Malformed, UnsupportedScope, WrongIssuer};
    let tbs = &list.tbs_cert_list;
    if tbs.version != Version::V2 {
        return Err(UnsupportedScope);
    }
    let mut key_seen = false;
    let mut number_seen = false;
    for ext in tbs.crl_extensions.iter().flatten() {
        if ext.critical {
            return Err(UnsupportedScope);
        }
        let value = ext.extn_value.as_bytes();
        match ext.extn_id {
            id if id == Oid::new_unwrap("2.5.29.35") && !key_seen => {
                let aki = AuthorityKeyIdentifier::from_der(value).map_err(|_| Malformed)?;
                if aki.authority_cert_issuer.is_some() || aki.authority_cert_serial_number.is_some()
                {
                    return Err(UnsupportedScope);
                }
                if aki.key_identifier.ok_or(WrongIssuer)?.as_bytes()
                    != issuer.subject_key_id().ok_or(WrongIssuer)?.as_slice()
                {
                    return Err(WrongIssuer);
                }
                key_seen = true;
            }
            id if id == Oid::new_unwrap("2.5.29.20") && !number_seen => {
                CrlNumber::from_der(value).map_err(|_| Malformed)?;
                number_seen = true;
            }
            _ => return Err(UnsupportedScope),
        }
    }
    if !key_seen {
        return Err(WrongIssuer);
    }
    for entry in tbs.revoked_certificates.iter().flatten() {
        if let Some(exts) = &entry.crl_entry_extensions {
            let [reason] = exts.as_slice() else {
                return Err(UnsupportedScope);
            };
            if reason.critical
                || reason.extn_id != Oid::new_unwrap("2.5.29.21")
                || CrlReason::from_der(reason.extn_value.as_bytes()).map_err(|_| Malformed)?
                    == CrlReason::RemoveFromCRL
            {
                return Err(UnsupportedScope);
            }
        }
    }
    Ok(())
}

fn direct_crl(
    issuer: &X509,
    subject: &X509,
    bytes: &[u8],
    at: u64,
) -> Result<G2NotListed, EvidenceError> {
    use EvidenceError::*;
    if bytes.is_empty() {
        return Err(Missing);
    }
    let list = CertificateList::from_der(bytes).map_err(|_| Malformed)?;
    let tbs = &list.tbs_cert_list;
    if list.signature_algorithm != tbs.signature {
        return Err(Malformed);
    }
    let name = issuer.subject_name().to_der().map_err(|_| Malformed)?;
    if tbs.issuer.to_der().map_err(|_| Malformed)? != name
        || subject.issuer_name().to_der().map_err(|_| Malformed)? != name
    {
        return Err(WrongIssuer);
    }
    let crl = X509Crl::from_der(bytes).map_err(|_| Malformed)?;
    let key = issuer.public_key().map_err(|_| WrongIssuer)?;
    if !crl.verify(&key).map_err(|_| BadSignature)? {
        return Err(BadSignature);
    }
    scope(&list, issuer)?;
    let this_update = tbs.this_update.to_unix_duration().as_secs();
    let next_update = tbs
        .next_update
        .ok_or(NotCurrent)?
        .to_unix_duration()
        .as_secs();
    if !(this_update..next_update).contains(&at) {
        return Err(NotCurrent);
    }
    if tbs.signature.oid != SHA256_RSA {
        return Err(UnsupportedAlgorithm);
    }
    match crl.get_by_cert(subject) {
        CrlStatus::Revoked(_) => Err(Revoked),
        CrlStatus::RemoveFromCrl(_) => Err(UnsupportedScope),
        CrlStatus::NotRevoked => Ok(G2NotListed {
            this_update,
            next_update,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::{
        asn1::{Asn1Object, Asn1OctetString, Asn1Time},
        bn::BigNum,
        hash::MessageDigest,
        pkey::{PKey, Private},
        rsa::Rsa,
        x509::{
            extension::{AuthorityKeyIdentifier, CrlNumber, SubjectKeyIdentifier},
            X509CrlBuilder, X509Extension, X509NameBuilder, X509RevokedBuilder,
        },
    };
    const AT: u64 = crate::tests::AT;

    // Ephemeral self-issued test issuer. No key or certificate leaves memory.
    fn fixture(key: &PKey<Private>, name: &str) -> X509 {
        let mut dn = X509NameBuilder::new().unwrap();
        dn.append_entry_by_text("CN", name).unwrap();
        let dn = dn.build();
        let mut cert = X509::builder().unwrap();
        cert.set_version(2).unwrap();
        cert.set_serial_number(&BigNum::from_u32(7).unwrap().to_asn1_integer().unwrap())
            .unwrap();
        cert.set_subject_name(&dn).unwrap();
        cert.set_issuer_name(&dn).unwrap();
        cert.set_pubkey(key).unwrap();
        cert.set_not_before(&Asn1Time::from_unix(AT as i64 - 100).unwrap())
            .unwrap();
        cert.set_not_after(&Asn1Time::from_unix(AT as i64 + 100).unwrap())
            .unwrap();
        let ski = SubjectKeyIdentifier::new()
            .build(&cert.x509v3_context(None, None))
            .unwrap();
        cert.append_extension(ski).unwrap();
        cert.sign(key, MessageDigest::sha256()).unwrap();
        cert.build()
    }

    fn signed(
        key: &PKey<Private>,
        ca: &X509,
        serial: u32,
        delta: bool,
        digest: MessageDigest,
    ) -> Vec<u8> {
        let mut list = X509CrlBuilder::new().unwrap();
        list.set_issuer_name(ca.subject_name()).unwrap();
        let start = Asn1Time::from_unix(AT as i64).unwrap();
        list.set_last_update(&start).unwrap();
        list.set_next_update(&Asn1Time::from_unix(AT as i64 + 60).unwrap())
            .unwrap();
        let mut entry = X509RevokedBuilder::new().unwrap();
        entry.set_revocation_date(&start).unwrap();
        entry
            .set_serial_number(&BigNum::from_u32(serial).unwrap().to_asn1_integer().unwrap())
            .unwrap();
        list.add_revoked(entry.build()).unwrap();
        let builder = X509::builder().unwrap();
        let aki = AuthorityKeyIdentifier::new()
            .keyid(true)
            .build(&builder.x509v3_context(Some(ca), None))
            .unwrap();
        list.append_extension(aki).unwrap();
        list.append_extension(
            CrlNumber::new(BigNum::from_u32(2).unwrap())
                .unwrap()
                .build()
                .unwrap(),
        )
        .unwrap();
        if delta {
            list.append_extension(
                X509Extension::new_from_der(
                    &Asn1Object::from_str("2.5.29.27").unwrap(),
                    true,
                    &Asn1OctetString::new_from_bytes(&[2, 1, 1]).unwrap(),
                )
                .unwrap(),
            )
            .unwrap();
        }
        list.sign(key, digest).unwrap();
        list.build().unwrap().to_der().unwrap()
    }

    #[test]
    fn offline_signed_lists() {
        use EvidenceError::*;
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let ca = fixture(&key, "Test CA");
        let other = fixture(&key, "Other CA");
        let inspect = |bytes: &[u8], at| direct_crl(&ca, &ca, bytes, at);
        let make = |cert, serial, delta| signed(&key, cert, serial, delta, MessageDigest::sha256());
        let mut bytes = make(&ca, 8, false);
        assert_eq!(
            inspect(&signed(&key, &ca, 8, false, MessageDigest::sha384()), AT),
            Err(UnsupportedAlgorithm)
        );
        let wrong_id = fixture(
            &PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap(),
            "Test CA",
        );
        assert_eq!(inspect(&make(&wrong_id, 8, false), AT), Err(WrongIssuer));
        assert_eq!(
            inspect(&bytes, AT),
            Ok(G2NotListed {
                this_update: AT,
                next_update: AT + 60
            })
        );
        assert_eq!(inspect(&bytes, AT - 1), Err(NotCurrent));
        assert_eq!(inspect(&bytes, AT + 60), Err(NotCurrent));
        assert_eq!(inspect(&[], AT), Err(Missing));
        assert_eq!(inspect(&bytes[1..], AT), Err(Malformed));
        assert_eq!(
            inspect(&[bytes.as_slice(), &[0]].concat(), AT),
            Err(Malformed)
        );
        assert_eq!(inspect(&make(&ca, 7, false), AT), Err(Revoked));
        assert_eq!(inspect(&make(&ca, 8, true), AT), Err(UnsupportedScope));
        assert_eq!(inspect(&make(&other, 8, false), AT), Err(WrongIssuer));
        *bytes.last_mut().unwrap() ^= 1;
        assert_eq!(inspect(&bytes, AT), Err(BadSignature));
    }
}
