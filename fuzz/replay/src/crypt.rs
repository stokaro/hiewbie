use hiewbie_core::transform::{
    TransformDirection, TransformExecution, TransformProgram, TransformSource, TransformWidth,
};

pub(super) fn check(input: &[u8]) {
    let Some((&choice, data)) = input.split_first() else {
        return;
    };
    let width = TransformWidth::ALL[usize::from(choice) % TransformWidth::ALL.len()];
    let direction = if choice & 4 == 0 {
        TransformDirection::Forward
    } else {
        TransformDirection::Backward
    };
    let split = data
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(data.len());
    let code = String::from_utf8_lossy(&data[..split]);
    let payload = data.get(split.saturating_add(1)..).unwrap_or_default();
    if let Ok(settings) = TransformSource::load(&code)
        && let Ok(encoded) = settings.store()
    {
        assert_eq!(TransformSource::load(&encoded).unwrap(), settings);
    }
    if let Ok(program) = TransformProgram::parse(&code)
        && let Ok(mut execution) =
            TransformExecution::new(program, width, direction, payload.to_vec())
    {
        let mut previous = 0;
        loop {
            let (done, total) = execution.progress();
            assert_eq!(total, payload.len());
            assert!(done >= previous && done.is_multiple_of(width.bytes()));
            previous = done;
            match execution.advance() {
                Ok(true) => {
                    assert_eq!(execution.output().unwrap().len(), payload.len());
                    break;
                }
                Ok(false) => assert!(execution.output().is_none()),
                Err(_) => {
                    assert!(execution.output().is_none());
                    break;
                }
            }
        }
    }

    // Exercise executable programs independently of arbitrary-source validity.
    // XOR is its own inverse with fresh register state, in either direction.
    let pair = match width {
        TransformWidth::Byte => "AL",
        TransformWidth::Word => "AX",
        TransformWidth::Dword => "EAX",
        TransformWidth::Qword => "RAX",
    };
    let mask = super::word(data, 0);
    let code = format!("XOR {pair},{mask:X}\nLOOP 1");
    let program = TransformProgram::parse(&code).unwrap();
    let len = data.len() / width.bytes() * width.bytes();
    if len == 0 {
        return;
    }
    let apply = |input: Vec<u8>| {
        let mut run = TransformExecution::new(program.clone(), width, direction, input).unwrap();
        while !run.advance().unwrap() {}
        run.output().unwrap().to_vec()
    };
    let transformed = apply(data[..len].to_vec());
    let expected = data[..len]
        .iter()
        .zip(mask.to_le_bytes()[..width.bytes()].iter().cycle())
        .map(|(byte, mask)| byte ^ mask)
        .collect::<Vec<_>>();
    assert_eq!(transformed, expected);
    assert_eq!(apply(transformed), data[..len]);
}
