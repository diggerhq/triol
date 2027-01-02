// SPDX-License-Identifier: Apache-2.0
//! One closed Developer ID path, independent of the timestamp and OS trust store.
pub mod revocation;
use super::{Error, Oid, SignedData};
use cms_format::{cert::CertificateChoices, signed_data::SignerIdentifier};
use der::Encode;
use openssl::x509::{X509VerifyResult, X509};
use x509_cert::Certificate;

// SHA-256 over complete DER from Apple's HTTPS PKI, independently of the
// archive. See README for source URLs. No fallback to a supplied root.
const ROOT: [u8; 32] = [
    0xb0, 0xb1, 0x73, 0xe, 0xcb, 0xc7, 0xff, 0x45, 0x5, 0x14, 0x2c, 0x49, 0xf1, 0x29, 0x5e, 0x6e,
    0xda, 0x6b, 0xca, 0xed, 0x7e, 0x2c, 0x68, 0xc5, 0xbe, 0x91, 0xb5, 0xa1, 0x10, 0x1, 0xf0, 0x24,
];
const G2: [u8; 32] = [
    0xf1, 0x6c, 0xd3, 0xc5, 0x4c, 0x7f, 0x83, 0xce, 0xa4, 0xbf, 0x1a, 0x3e, 0x6a, 0x8, 0x19, 0xc8,
    0xaa, 0xa8, 0xe4, 0xa1, 0x52, 0x8f, 0xd1, 0x44, 0x71, 0x5f, 0x35, 0x6, 0x43, 0xd2, 0xdf, 0x3a,
];
const SHA256_RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.11");
const RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.1");
const BASIC: Oid = Oid::new_unwrap("2.5.29.19");
const USAGE: Oid = Oid::new_unwrap("2.5.29.15");
const CA_USAGE: &[u8] = &[3, 2, 1, 6]; // keyCertSign and cRLSign

struct Path<'a> {
    leaf: &'a Certificate,
    issuer: &'a Certificate,
    root: &'a Certificate,
}

fn fingerprint(cert: &Certificate) -> Result<[u8; 32], Error> {
    Ok(openssl::sha::sha256(
        &cert.to_der().map_err(|_| Error::Signature)?,
    ))
}

fn select(data: &SignedData) -> Result<Path<'_>, Error> {
    let si = data.signer_infos.0.get(0).ok_or(Error::Signature)?;
    let SignerIdentifier::IssuerAndSerialNumber(id) = &si.sid else {
        return Err(Error::Unsupported);
    };
    let certs = &data.certificates.as_ref().ok_or(Error::Signature)?.0;
    if certs.len() != 3 || data.signer_infos.0.len() != 1 {
        return Err(Error::Unsupported);
    }
    let (mut leaf, mut issuer, mut root) = (None, None, None);
    for choice in certs.iter() {
        let CertificateChoices::Certificate(cert) = choice else {
            return Err(Error::Unsupported);
        };
        let tbs = &cert.tbs_certificate;
        if tbs.issuer == id.issuer && tbs.serial_number == id.serial_number {
            leaf = Some(cert);
        } else if tbs.subject == tbs.issuer {
            root = Some(cert);
        } else {
            issuer = Some(cert);
        }
    }
    Ok(Path {
        leaf: leaf.ok_or(Error::Signature)?,
        issuer: issuer.ok_or(Error::Signature)?,
        root: root.ok_or(Error::Signature)?,
    })
}

// Match exact DER for this profile. Never suppress unknown critical extensions.
fn extensions(cert: &Certificate, required: &[(Oid, bool, &[u8])]) -> Result<(), Error> {
    let mut seen = std::collections::BTreeSet::new();
    for ext in cert.tbs_certificate.extensions.iter().flatten() {
        if !seen.insert(ext.extn_id) {
            return Err(Error::Signature);
        }
        match required.iter().find(|(oid, _, _)| *oid == ext.extn_id) {
            Some((_, critical, value))
                if ext.critical == *critical && ext.extn_value.as_bytes() == *value => {}
            Some(_) => return Err(Error::Signature),
            None if ext.critical => return Err(Error::Unsupported),
            None => (),
        }
    }
    if required.iter().any(|(oid, _, _)| !seen.contains(oid)) {
        return Err(Error::Signature);
    }
    Ok(())
}

fn leaf_profile(cert: &Certificate, team: &[u8]) -> Result<(), Error> {
    let leaf = &cert.tbs_certificate;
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
    // Apple Developer ID CPS v5.0 §4.11.2. CA=false, digitalSignature only,
    // codeSigning only and the critical Developer ID Application marker.
    extensions(
        cert,
        &[
            (BASIC, true, &[0x30, 0]),
            (USAGE, true, &[3, 2, 7, 0x80]),
            (
                Oid::new_unwrap("2.5.29.37"),
                true,
                &[0x30, 10, 6, 8, 43, 6, 1, 5, 5, 7, 3, 3],
            ),
            (Oid::new_unwrap("1.2.840.113635.100.6.1.13"), true, &[5, 0]),
        ],
    )
}

fn issued_by(child: &Certificate, parent: &Certificate) -> Result<(), Error> {
    if child.tbs_certificate.issuer != parent.tbs_certificate.subject
        || child.signature_algorithm != child.tbs_certificate.signature
        || child.signature_algorithm.oid != SHA256_RSA
        || child.tbs_certificate.subject_public_key_info.algorithm.oid != RSA
    {
        return Err(Error::Signature);
    }
    let parse = |cert: &Certificate| {
        X509::from_der(&cert.to_der().map_err(|_| Error::Signature)?).map_err(|_| Error::Signature)
    };
    let parent = parse(parent)?;
    let child = parse(child)?;
    let key = parent.public_key().map_err(|_| Error::Signature)?;
    if parent.issued(&child) != X509VerifyResult::OK
        || !child.verify(&key).map_err(|_| Error::Signature)?
    {
        return Err(Error::Signature);
    }
    Ok(())
}

impl Path<'_> {
    fn check(&self, team: &[u8], at: u64) -> Result<(), Error> {
        if fingerprint(self.root)? != ROOT || fingerprint(self.issuer)? != G2 {
            return Err(Error::Signature);
        }
        for cert in [self.root, self.issuer, self.leaf] {
            let validity = cert.tbs_certificate.validity;
            if at < validity.not_before.to_unix_duration().as_secs()
                || at > validity.not_after.to_unix_duration().as_secs()
            {
                return Err(Error::Validity);
            }
        }
        // The independently pinned anchor does not rely on its self-signature.
        extensions(
            self.root,
            &[
                (BASIC, true, &[0x30, 3, 1, 1, 0xff]),
                (USAGE, true, CA_USAGE),
            ],
        )?;
        extensions(
            self.issuer,
            &[
                (BASIC, true, &[0x30, 6, 1, 1, 0xff, 2, 1, 0]), // CA, pathLen=0
                (USAGE, true, CA_USAGE),
                (Oid::new_unwrap("1.2.840.113635.100.6.2.6"), false, &[5, 0]),
            ],
        )?;
        leaf_profile(self.leaf, team)?;
        issued_by(self.issuer, self.root)?;
        issued_by(self.leaf, self.issuer)
    }
}

pub(super) fn check(data: &SignedData, team: &[u8], at: u64) -> Result<(), Error> {
    select(data)?.check(team, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find_signature, parse_cms, signed_data, Signature, DATA};
    use der::{asn1::OctetString, Decode};

    // Preserve the subject, key and all profile fields. Only the signature changes.
    fn altered(cert: &Certificate) -> Certificate {
        let mut bytes = cert.to_der().unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        Certificate::from_der(&bytes).unwrap()
    }

    #[test]
    #[ignore = "set GHOSTTY_ARM64 to the arm64 slice from probe.pinned_main"]
    fn pinned_developer_id_chain() {
        let image = std::fs::read(std::env::var_os("GHOSTTY_ARM64").unwrap()).unwrap();
        let sig = Signature::parse(&image, find_signature(&image).unwrap()).unwrap();
        let cms = parse_cms(sig.cms.unwrap()).unwrap();
        let data = signed_data(&cms, DATA).unwrap();
        let team = sig.cd.team_id.unwrap();
        let path = select(&data).unwrap();
        let at = crate::tests::AT;
        assert_eq!(path.check(team, at), Ok(()));
        let validity = path.leaf.tbs_certificate.validity;
        let first = validity.not_before.to_unix_duration().as_secs();
        let last = validity.not_after.to_unix_duration().as_secs();
        assert_eq!(path.check(team, first), Ok(()));
        assert_eq!(path.check(team, last), Ok(()));
        assert_eq!(path.check(team, first - 1), Err(Error::Validity));
        assert_eq!(path.check(team, last + 1), Err(Error::Validity));

        let wrong_root = altered(path.root);
        let wrong_issuer = altered(path.issuer);
        let wrong_leaf = altered(path.leaf);
        for invalid in [
            Path {
                root: &wrong_root,
                ..path
            },
            Path {
                issuer: &wrong_issuer,
                ..path
            },
            Path {
                leaf: &wrong_leaf,
                ..path
            },
        ] {
            assert_eq!(invalid.check(team, at), Err(Error::Signature));
        }
        assert_eq!(issued_by(path.leaf, path.root), Err(Error::Signature));
        assert_eq!(issued_by(&wrong_issuer, path.root), Err(Error::Signature));

        // Test the profile directly so a broken certificate signature cannot
        // mask acceptance of the wrong EKU or an unknown critical extension.
        let mut leaf = path.leaf.clone();
        let extensions = leaf.tbs_certificate.extensions.as_mut().unwrap();
        let eku = extensions
            .iter_mut()
            .find(|e| e.extn_id == Oid::new_unwrap("2.5.29.37"))
            .unwrap();
        let mut value = eku.extn_value.as_bytes().to_vec();
        *value.last_mut().unwrap() = 8; // timeStamping
        eku.extn_value = OctetString::new(value).unwrap();
        assert_eq!(leaf_profile(&leaf, team), Err(Error::Signature));

        let mut leaf = path.leaf.clone();
        let extensions = leaf.tbs_certificate.extensions.as_mut().unwrap();
        let mut unknown = extensions[0].clone();
        unknown.extn_id = Oid::new_unwrap("1.2.3.4");
        unknown.critical = true;
        extensions.push(unknown);
        assert_eq!(leaf_profile(&leaf, team), Err(Error::Unsupported));
    }
}
