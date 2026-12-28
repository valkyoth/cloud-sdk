use super::*;

fn accepts<O: Operation>(cx: Case<'_>, request: &Record<'_, O>) -> Result<()> {
    let client = cx.client::<O>(&[]);
    let _ = client.prepare(request, cx.intent)?;
    Ok(())
}

#[test]
fn size_checks_precede_permit_and_clear_inputs() -> Result<()> {
    for size in [0, 65_535, 65_536] {
        let mut bytes = alloc::vec![0x4a;size];
        {
            let input = SecretBuffer::new(&mut bytes);
            let request = Encrypt::request(KEY, input.as_slice())?;
            let payload = Payload {
                data: &input,
                associated: None,
            };
            let effect = remote(Algorithm::Aes256Gcm, Call::Encrypt(payload));
            let cx = review(&effect);
            match size {
                0 => cx.rejects(&request, ContractError::Value),
                65_535 => accepts(cx, &request)?,
                _ => cx.rejects(&request, ContractError::Limit),
            }
        }
        assert!(bytes.iter().all(|b| *b == 0));
    }
    for size in [131_071, 131_072] {
        let mut bytes = alloc::vec![0;size];
        let input = SecretBuffer::new(&mut bytes);
        let request = Decrypt::request(KEY, input.as_slice())?;
        let payload = Payload {
            data: &input,
            associated: None,
        };
        let effect = remote(Algorithm::Aes256Gcm, Call::Decrypt(payload));
        if size == 131_071 {
            accepts(review(&effect), &request)?;
        } else {
            review(&effect).rejects(&request, ContractError::Limit);
        }
    }
    Ok(())
}

#[test]
fn context_wrapping_and_message_limits_are_distinct() -> Result<()> {
    let mut buffer = alloc::vec![0;4097];
    let input = SecretBuffer::new(&mut buffer);
    let mut single = [1];
    let small = SecretBuffer::new(&mut single);
    let alias = Payload {
        data: &small,
        associated: Some(&small),
    };
    review(&remote(Algorithm::Aes256Gcm, Call::Encrypt(alias))).rejects(
        &Encrypt::request(KEY, small.as_slice())?
            .with(Encrypt::ASSOCIATED_DATA, small.as_slice())?,
        ContractError::Intent,
    );
    let payload = Payload {
        data: &small,
        associated: Some(&input),
    };
    let request = Encrypt::request(KEY, small.as_slice())?
        .with(Encrypt::ASSOCIATED_DATA, input.as_slice())?;
    review(&remote(Algorithm::Aes256Gcm, Call::Encrypt(payload)))
        .rejects(&request, ContractError::Limit);
    let payload = Payload {
        data: &input,
        associated: None,
    };
    review(&remote(Algorithm::Kem1024, Call::Unwrap(payload))).rejects(
        &UnwrapKey::request(KEY, input.as_slice())?,
        ContractError::Limit,
    );
    review(&remote(Algorithm::Dsa44, Call::Sign(Message::Raw(&input)))).rejects(
        &Sign::request(KEY)?.with(Sign::MSG, input.as_slice())?,
        ContractError::Limit,
    );
    review(&remote(
        Algorithm::Dsa65,
        Call::Sign(Message::ExternalMu(&small)),
    ))
    .rejects(
        &Sign::request(KEY)?.with(Sign::EXTERNAL_MU, small.as_slice())?,
        ContractError::Value,
    );
    for size in [2048, 2049] {
        let mut bytes = alloc::vec![0;size];
        let guard = SecretBuffer::new(&mut bytes);
        let effect = remote(
            Algorithm::Kem768,
            Call::Wrap(Payload {
                data: &guard,
                associated: None,
            }),
        );
        let wrap = WrapKey::request(KEY, guard.as_slice())?;
        if size == 2048 {
            accepts(review(&effect), &wrap)?;
        } else {
            review(&effect).rejects(&wrap, ContractError::Limit);
        }
    }
    Ok(())
}
