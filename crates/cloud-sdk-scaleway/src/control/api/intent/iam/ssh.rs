use super::*;
use crate::control::iam::v1alpha1::api::CreateSSHKey;

/// Scaleway v1alpha1 public key encodings. Syntax is not proof of key ownership.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SshAlgorithm {
    /// SSH Ed25519.
    Ed25519,
    /// RSA public key (not a signature algorithm choice).
    Rsa,
    /// Legacy DSA; subject to the caller's independent algorithm policy.
    Dss,
    /// Uncompressed NIST P-256 point.
    NistP256,
    /// Uncompressed NIST P-384 point.
    NistP384,
    /// Uncompressed NIST P-521 point.
    NistP521,
}

/// One checked SSH public key, borrowing the original OpenSSH line.
/// Does not accept private keys, options, certificate entries or multiline input.
#[derive(Clone, Copy)]
pub struct SshPublicKey<'a> {
    line: &'a str,
    algorithm: SshAlgorithm,
}

impl fmt::Debug for SshPublicKey<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("SshPublicKey([redacted])")
    }
}

impl<'a> SshPublicKey<'a> {
    /// Validate framing and canonical base64. Does not verify cryptographic
    /// properties such as curve membership or possession of a corresponding key.
    pub fn parse(line: &'a str) -> Result<Self> {
        if line.len() > 65_000 {
            return Err(ContractError::Limit);
        }
        if line.contains(char::is_control) || line.trim() != line {
            return Err(ContractError::Value);
        }
        let (kind, tail) = line.split_once(' ').ok_or(ContractError::Value)?;
        let encoded = tail
            .trim_start_matches(' ')
            .split(' ')
            .next()
            .ok_or(ContractError::Value)?;
        // The largest accepted wire object is an RSA key with a 16384-bit modulus.
        let mut bytes = [0; 2_100];
        let n = base64_ng::STANDARD
            .decode_slice(encoded.as_bytes(), &mut bytes)
            .map_err(|_| ContractError::Value)?;
        let mut blob = Blob(bytes.get(..n).ok_or(ContractError::Value)?);
        if blob.field()? != kind.as_bytes() {
            return Err(ContractError::Value);
        }
        let algorithm = match kind {
            "ssh-ed25519" => {
                let raw = blob.field()?;
                if raw.len() != 32 || raw.iter().all(|b| *b == 0) {
                    return Err(ContractError::Value);
                }
                SshAlgorithm::Ed25519
            }
            "ssh-rsa" => {
                let exponent = blob.positive()?;
                if exponent.len() > 8 || exponent == [1] || !odd(exponent) {
                    return Err(ContractError::Value);
                }
                let modulus = blob.positive()?;
                if !(256..=2048).contains(&modulus.len())
                    || !odd(modulus)
                    || modulus.len() == 256 && modulus.first().is_none_or(|b| *b < 128)
                {
                    return Err(ContractError::Value);
                }
                SshAlgorithm::Rsa
            }
            "ssh-dss" => {
                let p = blob.positive()?;
                let q = blob.positive()?;
                if p.len() != 128 || q.len() != 20 || !odd(p) || !odd(q) {
                    return Err(ContractError::Value);
                }
                for max in [128, 128] {
                    if blob.positive()?.len() > max {
                        return Err(ContractError::Value);
                    }
                }
                SshAlgorithm::Dss
            }
            "ecdsa-sha2-nistp256" => blob.point(b"nistp256", 65, SshAlgorithm::NistP256)?,
            "ecdsa-sha2-nistp384" => blob.point(b"nistp384", 97, SshAlgorithm::NistP384)?,
            "ecdsa-sha2-nistp521" => blob.point(b"nistp521", 133, SshAlgorithm::NistP521)?,
            _ => return Err(ContractError::Value),
        };
        if !blob.0.is_empty() {
            return Err(ContractError::Value);
        }
        Ok(Self { line, algorithm })
    }

    /// The validated public key encoding.
    #[must_use]
    pub const fn algorithm(self) -> SshAlgorithm {
        self.algorithm
    }

    /// Construct a typed registration using the same bytes reviewed in the intent.
    pub fn registration(
        self,
        name: &'a str,
        project: ProjectId<'a>,
    ) -> Result<Record<'a, CreateSSHKey>> {
        CreateSSHKey::request(name, self.line, project.as_str())
    }

    pub(super) const fn line(self) -> &'a str {
        self.line
    }
}

struct Blob<'a>(&'a [u8]);

impl<'a> Blob<'a> {
    fn field(&mut self) -> Result<&'a [u8]> {
        let (prefix, rest) = self
            .0
            .split_first_chunk::<4>()
            .ok_or(ContractError::Value)?;
        let len = usize::try_from(u32::from_be_bytes(*prefix)).map_err(|_| ContractError::Limit)?;
        let (value, tail) = rest.split_at_checked(len).ok_or(ContractError::Value)?;
        self.0 = tail;
        Ok(value)
    }

    // RFC 4251 mpint: a leading sign octet is required exactly when the high bit is set.
    fn positive(&mut self) -> Result<&'a [u8]> {
        let bytes = self.field()?;
        match bytes {
            [0, rest @ ..] if rest.first().is_some_and(|b| *b >= 128) => Ok(rest),
            [1..=127, ..] => Ok(bytes),
            _ => Err(ContractError::Value),
        }
    }

    fn point(&mut self, curve: &[u8], len: usize, algorithm: SshAlgorithm) -> Result<SshAlgorithm> {
        let name = self.field()?;
        let point = self.field()?;
        if name != curve
            || point.len() != len
            || point.first() != Some(&4)
            || point.iter().skip(1).all(|b| *b == 0)
        {
            return Err(ContractError::Value);
        }
        Ok(algorithm)
    }
}

fn odd(bytes: &[u8]) -> bool {
    bytes.last().is_some_and(|b| b & 1 == 1)
}
