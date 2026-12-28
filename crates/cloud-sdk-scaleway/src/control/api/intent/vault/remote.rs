//! Metered remote KMS operations. All inputs are opaque bytes, never locally
//! transformed except for wire Base64. The caller must independently verify
//! key identity, purpose, algorithm, context and rotation before authorization.
use super::*;
use key::Algorithm;

mod handoff;
pub use handoff::{DataKey, Decryption, Verification};

const PLAINTEXT: usize = 65_535;
const CIPHERTEXT: usize = 131_071;
const SIGNATURE: usize = 8192;
const WRAPPED: usize = 4096;
const UNWRAPPED: usize = 2048;
const CONTEXT: usize = 4096;

/// Exact input and independently selected authentication context.
/// Pass the same guarded slices to the generated operation constructor.
/// Omission and a zero-length byte string are not interchangeable.
#[derive(Clone, Copy)]
pub struct Payload<'a> {
    /// Opaque plaintext or ciphertext, according to the reviewed operation.
    pub data: &'a SecretBuffer<'a>,
    /// Optional, nonempty associated data. Must match the original context.
    pub associated: Option<&'a SecretBuffer<'a>>,
}

/// Reviewed signing input. The original message, not external_mu, is needed
/// for verification of either ML-DSA signing mode.
#[derive(Clone, Copy)]
pub enum Message<'a> {
    /// Precomputed digest, only for ECDSA and RSA.
    Digest(&'a SecretBuffer<'a>),
    /// Full message for ML-DSA.
    Raw(&'a SecretBuffer<'a>),
    /// Already computed 64-byte representative for ML-DSA signing only.
    ExternalMu(&'a SecretBuffer<'a>),
}

/// Release policy for a newly generated AES-256-GCM data key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// Retain the protected ciphertext only.
    CiphertextOnly,
    /// Also release ephemeral plaintext once to the caller.
    WithPlaintext,
}

/// One explicitly authorized request. The key algorithm is an observed
/// property of the key, not an arbitrary algorithm override on the wire.
#[derive(Clone, Copy)]
pub enum Call<'a> {
    /// Encrypt with a symmetric or asymmetric encryption key.
    Encrypt(Payload<'a>),
    /// Decrypt and preserve optional ciphertext under a newer rotation.
    Decrypt(Payload<'a>),
    /// Generate a data key for external use. The service does not store it.
    Generate(Release),
    /// Wrap an opaque key using an encapsulation key.
    Wrap(Payload<'a>),
    /// Unwrap an opaque key using an encapsulation key.
    Unwrap(Payload<'a>),
    /// Sign a specific digest, raw message or external representative.
    Sign(Message<'a>),
    /// Verify the supplied signature against a digest or original message.
    Verify(Message<'a>, &'a SecretBuffer<'a>),
}

fn payload(s: Subject<'_>, p: Payload<'_>, field: &str, max: usize) -> Result<()> {
    protected::input(s, field, Some(p.data), max)?;
    // Associated data may be transmitted in clear. Do not let a caller pass
    // the plaintext itself as the authentication context by mistake.
    confirm(
        p.associated
            .is_none_or(|context| !core::ptr::eq(p.data, context)),
    )?;
    protected::input(s, "associated_data", p.associated, CONTEXT)
}

fn message(s: Subject<'_>, m: Message<'_>, algorithm: Algorithm, sign: bool) -> Result<()> {
    confirm(algorithm.usage() == "asymmetric_signing")?;
    let ml = matches!(
        algorithm,
        Algorithm::Dsa44 | Algorithm::Dsa65 | Algorithm::Dsa87
    );
    let (field, guard, min, max) = match m {
        Message::Digest(digest) if !ml => {
            let n = if algorithm == Algorithm::EcP384 {
                48
            } else {
                32
            };
            ("digest", digest, n, n)
        }
        Message::Raw(msg) if ml => ("msg", msg, 1, 4096),
        Message::ExternalMu(mu) if ml && sign => ("external_mu", mu, 64, 64),
        _ => return Err(ContractError::Intent),
    };
    protected::input(s, field, Some(guard), max)?;
    valid(guard.as_slice().len() >= min)
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    let (now, Action::Remote(key, call)) = reviewed(s)? else {
        return Err(ContractError::Intent);
    };
    confirm(required(s, "key_id")? == key.id.as_str() && key.state == key::State::Enabled)?;
    key.available(now)?;
    let alg = key.algorithm;
    let encryption = matches!(
        alg.usage(),
        "symmetric_encryption" | "asymmetric_encryption"
    );
    let kem = alg.usage() == "key_encapsulation";
    match (op, call) {
        ("Encrypt", Call::Encrypt(p)) | ("Decrypt", Call::Decrypt(p)) => {
            confirm(encryption && (alg == Algorithm::Aes256Gcm || p.associated.is_none()))?;
            if op == "Encrypt" {
                payload(s, p, "plaintext", PLAINTEXT)
            } else {
                payload(s, p, "ciphertext", CIPHERTEXT)
            }
        }
        ("GenerateDataKey", Call::Generate(release)) => confirm(
            encryption
                && required(s, "algorithm")? == Algorithm::Aes256Gcm.name()
                && flag(s, "without_plaintext")? == (release == Release::CiphertextOnly),
        ),
        ("WrapKey", Call::Wrap(p)) if kem => payload(s, p, "plaintext", UNWRAPPED),
        ("UnwrapKey", Call::Unwrap(p)) if kem => payload(s, p, "ciphertext", WRAPPED),
        ("Sign", Call::Sign(m)) => message(s, m, alg, true),
        ("Verify", Call::Verify(m, signature)) => {
            message(s, m, alg, false)?;
            protected::input(s, "signature", Some(signature), SIGNATURE)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "Encrypt" => {
            strict::<k::EncryptResponse>(data)?;
            protected::encoded(data, "ciphertext", CIPHERTEXT)?;
        }
        "Decrypt" => {
            strict::<k::DecryptResponse>(data)?;
            protected::encoded(data, "plaintext", PLAINTEXT)?;
            if present(data, "ciphertext")?.is_some() {
                protected::encoded(data, "ciphertext", CIPHERTEXT)?;
            }
        }
        "GenerateDataKey" => {
            strict::<k::DataKey>(data)?;
            returned(s, data, "algorithm")?;
            protected::encoded(data, "ciphertext", CIPHERTEXT)?;
            if flag(s, "without_plaintext")? {
                valid(present(data, "plaintext")?.is_none())?;
            } else {
                valid(protected::encoded(data, "plaintext", 32)? == 32)?;
            }
        }
        "WrapKey" => {
            strict::<k::WrapKeyResponse>(data)?;
            protected::encoded(data, "ciphertext", WRAPPED)?;
        }
        "UnwrapKey" => {
            strict::<k::UnwrapKeyResponse>(data)?;
            protected::encoded(data, "plaintext", UNWRAPPED)?;
        }
        "Sign" => {
            strict::<k::SignResponse>(data)?;
            protected::encoded(data, "signature", SIGNATURE)?;
        }
        "Verify" => {
            strict::<k::VerifyResponse>(data)?;
            data.required("valid")?.boolean()?;
        }
        _ => return Err(ContractError::Route),
    }
    equal(data.required("key_id")?, required(s, "key_id")?)
}
