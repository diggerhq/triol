// SPDX-License-Identifier: Apache-2.0
//! Host-only Developer ID integrity checks (RFC 5652 and RFC 3161).
//! Neither a valid signature nor a matching timestamp imprint establishes trust.
#![forbid(unsafe_code)]

use asn1_rs::{Any, Class, FromBer, Tag};
use cms_format::{content_info::ContentInfo, signed_data::SignedData};
use der::{asn1::OctetString, oid::ObjectIdentifier as Oid, Decode, Encode};
use openssl::cms::{CMSOptions, CmsContentInfo};
use tirol_codesign::{find_signature, sha::HashType, Signature};
use x509_tsp::TstInfo;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Image,
    Signature,
    Timestamp,
    Unsupported,
}

/// Intentionally uninhabited until an independent trust policy is available.
#[derive(Debug)]
pub enum AuthenticatedSigner {}

const SIGNED: Oid = Oid::new_unwrap("1.2.840.113549.1.7.2");
const DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.1");
const TIMESTAMP: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.14");
const TST_INFO: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.1.4");
const SHA256: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.2.1");

pub fn verify(image: &[u8], signature: &Signature<'_>) -> Result<AuthenticatedSigner, Error> {
    let range = find_signature(image).map_err(|_| Error::Image)?;
    let actual = Signature::parse(image, range).map_err(|_| Error::Image)?;
    // Public parsed fields are caller-controlled. Use only the fresh parse below.
    if range != signature.range
        || !std::ptr::eq(actual.bytes, signature.bytes)
        || !std::ptr::eq(actual.cd.bytes, signature.cd.bytes)
        || actual.cms != signature.cms
        || range.offset as u64 + range.size as u64 != image.len() as u64
        || actual.cd.code_limit != u64::from(range.offset)
        || actual.cd.n_code_slots == 0
    {
        return Err(Error::Image);
    }
    if actual.is_adhoc()
        || actual.cds[1..].iter().any(Option::is_some)
        || !matches!(actual.cd.hash_type, HashType::Sha256)
    {
        return Err(Error::Unsupported);
    }
    let primary = actual.cds[0].ok_or(Error::Signature)?;
    actual.verify_all_pages(image).map_err(|_| Error::Image)?;
    let team = primary.team_id.ok_or(Error::Signature)?;
    let (token, signature_bytes) =
        detached(actual.cms.ok_or(Error::Signature)?, primary.bytes, team)?;
    timestamp(&token, &signature_bytes)?;

    // No approved anchor, Developer ID/Team policy, TSA chain, time or
    // revocation policy yet. Never promote integrity alone to a signer.
    Err(Error::Unsupported)
}

// OpenSSL's decoder accepts a prefix. Frame the original input first,
// including the end-of-contents octets of indefinite-length sequences.
fn single_sequence(bytes: &[u8]) -> bool {
    matches!(Any::from_ber(bytes), Ok(([], value))
        if value.class() == Class::Universal && value.tag() == Tag::Sequence
            && value.header.constructed())
}

fn parse_cms(bytes: &[u8]) -> Option<CmsContentInfo> {
    if !single_sequence(bytes) {
        return None;
    }
    CmsContentInfo::from_der(bytes).ok()
}

// OpenSSL accepts Apple's indefinite-length BER. Decode its DER representation
// for structural checks. Only the original CMS is used to verify the signature.
fn signed_data(cms: &CmsContentInfo, kind: Oid) -> Option<SignedData> {
    let info = ContentInfo::from_der(&cms.to_der().ok()?).ok()?;
    if info.content_type != SIGNED {
        return None;
    }
    let data = info.content.decode_as::<SignedData>().ok()?;
    (data.encap_content_info.econtent_type == kind && data.signer_infos.0.len() == 1)
        .then_some(data)
}

// Narrow leaf profile from Apple's Developer ID CPS v5.0 §4.11.2.
// Check only claims here. The issuer and the team still need independent
// authentication. No critical extension can be silently ignored.
fn leaf_profile(data: &SignedData, team: &[u8]) -> Result<(), Error> {
    use cms_format::{cert::CertificateChoices, signed_data::SignerIdentifier};
    let si = data.signer_infos.0.get(0).ok_or(Error::Signature)?;
    let SignerIdentifier::IssuerAndSerialNumber(id) = &si.sid else {
        return Err(Error::Unsupported);
    };
    let mut matches = data
        .certificates
        .iter()
        .flat_map(|certs| certs.0.iter())
        .filter_map(|c| {
            let CertificateChoices::Certificate(cert) = c else {
                return None;
            };
            let tbs = &cert.tbs_certificate;
            (tbs.issuer == id.issuer && tbs.serial_number == id.serial_number).then_some(tbs)
        });
    let leaf = matches.next().ok_or(Error::Signature)?;
    if matches.next().is_some() {
        return Err(Error::Signature);
    }
    if leaf.signature.oid != Oid::new_unwrap("1.2.840.113549.1.1.11")
        || leaf.subject_public_key_info.algorithm.oid != Oid::new_unwrap("1.2.840.113549.1.1.1")
    {
        return Err(Error::Unsupported);
    }
    let mut ous = leaf
        .subject
        .0
        .iter()
        .flat_map(|rdn| rdn.0.iter())
        .filter(|a| a.oid == Oid::new_unwrap("2.5.4.11"));
    if team.is_empty()
        || ous.next().map(|ou| ou.value.value()) != Some(team)
        || ous.next().is_some()
    {
        return Err(Error::Signature);
    }
    // Exact DER for CA=false, digitalSignature alone, codeSigning alone,
    // and the Developer ID Application marker (NULL).
    let required: [(Oid, &[u8]); 4] = [
        (Oid::new_unwrap("2.5.29.19"), &[0x30, 0]),
        (Oid::new_unwrap("2.5.29.15"), &[3, 2, 7, 0x80]),
        (
            Oid::new_unwrap("2.5.29.37"),
            &[0x30, 10, 6, 8, 43, 6, 1, 5, 5, 7, 3, 3],
        ),
        (Oid::new_unwrap("1.2.840.113635.100.6.1.13"), &[5, 0]),
    ];
    let mut seen = [false; 4];
    for ext in leaf.extensions.iter().flatten() {
        if let Some(i) = required.iter().position(|(oid, _)| *oid == ext.extn_id) {
            if seen[i] || !ext.critical || ext.extn_value.as_bytes() != required[i].1 {
                return Err(Error::Signature);
            }
            seen[i] = true;
        } else if ext.critical {
            return Err(Error::Unsupported);
        }
    }
    if seen.contains(&false) {
        return Err(Error::Signature);
    }
    Ok(())
}

// NO_SIGNER_CERT_VERIFY isolates the cryptographic operation. This helper
// cannot return an authenticated identity or a trusted signing time.
fn detached(bytes: &[u8], directory: &[u8], team: &[u8]) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let flags = CMSOptions::BINARY | CMSOptions::NO_SIGNER_CERT_VERIFY;
    let mut cms = parse_cms(bytes).ok_or(Error::Signature)?;
    let data = signed_data(&cms, DATA).ok_or(Error::Signature)?;
    let signer = data.signer_infos.0.get(0).ok_or(Error::Signature)?;
    if data.encap_content_info.econtent.is_some()
        || signer.signed_attrs.is_none()
        || signer.digest_alg.oid != SHA256
    {
        return Err(Error::Unsupported);
    }
    cms.verify(None, None, Some(directory), None, flags)
        .map_err(|_| Error::Signature)?;
    leaf_profile(&data, team)?;
    let mut tokens = signer
        .unsigned_attrs
        .iter()
        .flat_map(|attrs| attrs.iter())
        .filter(|attr| attr.oid == TIMESTAMP);
    let token = tokens.next().ok_or(Error::Timestamp)?;
    if tokens.next().is_some() || token.values.len() != 1 {
        return Err(Error::Timestamp);
    }
    let raw = token
        .values
        .get(0)
        .ok_or(Error::Timestamp)?
        .to_der()
        .map_err(|_| Error::Timestamp)?;
    Ok((raw, signer.signature.as_bytes().to_vec()))
}

fn timestamp(raw: &[u8], signature: &[u8]) -> Result<(), Error> {
    let mut token = parse_cms(raw).ok_or(Error::Timestamp)?;
    let data = signed_data(&token, TST_INFO).ok_or(Error::Timestamp)?;
    let payload = data
        .encap_content_info
        .econtent
        .ok_or(Error::Timestamp)?
        .decode_as::<OctetString>()
        .map_err(|_| Error::Timestamp)?;
    let info = TstInfo::from_der(payload.as_bytes()).map_err(|_| Error::Timestamp)?;
    if info.message_imprint.hash_algorithm.oid != SHA256 {
        return Err(Error::Unsupported);
    }
    if info.message_imprint.hashed_message.as_bytes() != openssl::sha::sha256(signature) {
        return Err(Error::Timestamp);
    }
    let signer = data.signer_infos.0.get(0).ok_or(Error::Timestamp)?;
    if signer.digest_alg.oid != SHA256 || signer.signed_attrs.is_none() {
        // In particular, a SHA-256 imprint does not authorize a SHA-1 token.
        return Err(Error::Unsupported);
    }
    token
        .verify(
            None,
            None,
            None,
            None,
            CMSOptions::BINARY | CMSOptions::NO_SIGNER_CERT_VERIFY,
        )
        .map_err(|_| Error::Timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumes_exactly_one_ber_sequence() {
        let definite = [0x30, 2, 5, 0];
        let nested = [0x30, 0x80, 0x30, 0x80, 5, 0, 0, 0, 0, 0];
        for valid in [definite.as_slice(), nested.as_slice()] {
            assert!(single_sequence(valid));
            for end in 0..valid.len() {
                assert!(!single_sequence(&valid[..end]));
            }
            for suffix in [&[0][..], &[0, 0], valid] {
                assert!(!single_sequence(&[valid, suffix].concat()));
            }
        }
        assert!(!single_sequence(&[0x10, 0]));
        assert!(!single_sequence(&[0xb0, 0]));
    }

    #[test]
    fn invalid_cms() {
        assert_eq!(detached(&[0x30, 0], b"cd", b"team"), Err(Error::Signature));
        assert_eq!(timestamp(&[], b"sig"), Err(Error::Timestamp));
    }

    #[test]
    #[ignore = "set GHOSTTY_ARM64 to the arm64 slice from probe.pinned_main"]
    fn pinned_ghostty() {
        let image = std::fs::read(std::env::var_os("GHOSTTY_ARM64").unwrap()).unwrap();
        let sig = Signature::parse(&image, find_signature(&image).unwrap()).unwrap();
        let cms = sig.cms.unwrap();
        let cd = sig.cds[0].unwrap().bytes;
        eprintln!("{}", openssl::version::version());
        let team = sig.cd.team_id.unwrap();
        let (token, value) = detached(cms, cd, team).unwrap();
        for invalid in [
            &cms[..cms.len() - 1],
            &[cms, &[0]].concat(),
            &[cms, cms].concat(),
        ] {
            assert_eq!(detached(invalid, cd, team), Err(Error::Signature));
        }
        assert_eq!(
            timestamp(&token[..token.len() - 1], &value),
            Err(Error::Timestamp)
        );
        let mut trailing = token.clone();
        trailing.push(0);
        assert_eq!(timestamp(&trailing, &value), Err(Error::Timestamp));
        let tsa = signed_data(&parse_cms(&token).unwrap(), TST_INFO).unwrap();
        assert_eq!(
            tsa.signer_infos.0.get(0).unwrap().digest_alg.oid,
            Oid::new_unwrap("1.3.14.3.2.26")
        );
        assert_eq!(timestamp(&token, &value), Err(Error::Unsupported));
        assert_eq!(timestamp(&token, b"unrelated"), Err(Error::Timestamp));
        assert_eq!(detached(cms, cd, b"wrong team"), Err(Error::Signature));
        let oid = [0x06, 11, 42, 134, 72, 134, 247, 13, 1, 9, 16, 2, 14];
        let pos = cms.windows(oid.len()).position(|w| w == oid).unwrap();
        let mut missing = cms.to_vec();
        missing[pos + oid.len() - 1] = 15;
        assert_eq!(detached(&missing, cd, team), Err(Error::Timestamp));
        let mut bad = cd.to_vec();
        bad[0] ^= 1;
        assert_eq!(detached(cms, &bad, team), Err(Error::Signature));
        assert_eq!(verify(&image, &sig).unwrap_err(), Error::Unsupported);
        let mut changed = image.clone();
        assert_eq!(verify(&changed, &sig).unwrap_err(), Error::Image);
        changed[0x4000] ^= 1;
        let other = Signature::parse(&changed, find_signature(&changed).unwrap()).unwrap();
        assert_eq!(verify(&changed, &other).unwrap_err(), Error::Image);
    }
}
