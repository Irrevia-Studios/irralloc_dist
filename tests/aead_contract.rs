use chacha20poly1305::{
    XChaCha20Poly1305,
    aead::{AeadInOut as _, KeyInit as _, inout::InOutBuf},
};

fn main() {
    let cipher = XChaCha20Poly1305::new((&[7; 32]).into());
    let nonce = [3; 24];
    for length in [0, 1, 15, 16, 17, 64, 257] {
        let plaintext = vec![9; length];
        let mut ciphertext = plaintext.clone();
        let tag = cipher
            .encrypt_inout_detached(
                (&nonce).into(),
                b"contract",
                ciphertext.as_mut_slice().into(),
            )
            .unwrap();
        let mut valid = ciphertext.clone();
        cipher
            .decrypt_inout_detached(
                (&nonce).into(),
                b"contract",
                valid.as_mut_slice().into(),
                &tag,
            )
            .unwrap();
        assert_eq!(valid, plaintext);

        let mut wrong_tag = tag;
        wrong_tag[0] ^= 1;
        let mut in_place = ciphertext.clone();
        assert!(
            cipher
                .decrypt_inout_detached(
                    (&nonce).into(),
                    b"contract",
                    in_place.as_mut_slice().into(),
                    &wrong_tag,
                )
                .is_err()
        );
        assert!(in_place.iter().all(|&byte| byte == 0));

        let mut separate = vec![0xa5; length];
        assert!(
            cipher
                .decrypt_inout_detached(
                    (&nonce).into(),
                    b"contract",
                    InOutBuf::new(&ciphertext, &mut separate).unwrap(),
                    &wrong_tag,
                )
                .is_err()
        );
        assert!(separate.iter().all(|&byte| byte == 0));
    }
    println!("AEAD valid round trips and failed-authentication clearing passed");
}
