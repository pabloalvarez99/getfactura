#![allow(clippy::unwrap_used)]

use std::fs;

use super::*;

fn llave(n: u8) -> Llave {
    let puesta = Llave::desde(|llave| {
        llave.fill(n);
        Ok(true)
    });
    puesta.unwrap().unwrap()
}

const SECRETO: &[u8] = b"una llave privada inventada";
const AQUI: Lugar = Lugar::Folios {
    empresa: "e",
    id: "1",
};

#[test]
fn cada_cifrado_usa_un_nonce_nuevo_y_no_muestra_nada() {
    let todos: Vec<Vec<u8>> = (0..200)
        .map(|_| cifrar(&llave(1), AQUI, SECRETO).unwrap())
        .collect();
    for (i, uno) in todos.iter().enumerate() {
        assert_eq!(&**descifrar(&llave(1), AQUI, uno).unwrap(), SECRETO);
        assert!(!uno.windows(6).any(|v| SECRETO.windows(6).any(|s| s == v)));
        assert!(todos[..i].iter().all(|otro| otro[..12] != uno[..12]));
    }
    assert_eq!(format!("{:?}", llave(7)), "Llave(..)");
}

#[test]
fn no_se_abre_con_otra_llave_ni_en_otro_lugar_ni_cambiado() {
    let guardado = cifrar(&llave(1), AQUI, SECRETO).unwrap();
    assert!(descifrar(&llave(2), AQUI, &guardado).is_none());
    for otro in [
        Lugar::Folios {
            empresa: "e",
            id: "2",
        },
        Lugar::Folios {
            empresa: "f",
            id: "1",
        },
        Lugar::Certificado {
            empresa: "e",
            id: "1",
        },
        Lugar::Autoridad { id: "1" },
        // Lo mismo, cortado en otra parte.
        Lugar::Folios {
            empresa: "",
            id: "e1",
        },
    ] {
        assert!(descifrar(&llave(1), otro, &guardado).is_none(), "{otro:?}");
    }
    for i in 0..guardado.len() {
        let mut cambiado = guardado.clone();
        cambiado[i] ^= 1;
        assert!(descifrar(&llave(1), AQUI, &cambiado).is_none(), "byte {i}");
        assert!(descifrar(&llave(1), AQUI, &guardado[..i]).is_none(), "{i}");
    }
}

#[test]
fn el_archivo_es_del_dueno_y_nunca_se_pisa() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("datos").join("g.db");
    let llavero = ArchivoDeLlave::junto_a(&base).unwrap();
    let archivo = dir.path().join("datos").join("g.db.llave");
    assert!(llavero.leer().unwrap().is_none());

    let primera = *llave_o_nueva(&llavero).unwrap().secreto();
    assert_eq!(fs::read(&archivo).unwrap(), primera);
    assert_ne!(primera, [0; 32]);
    assert_eq!(llave_o_nueva(&llavero).unwrap().secreto(), &primera);
    assert_eq!(
        llavero.guardar(&llave(9)).unwrap_err(),
        ErrorAlmacen::DestinoExiste
    );
    assert_eq!(fs::read(&archivo).unwrap(), primera);
    assert_eq!(fs::read_dir(archivo.parent().unwrap()).unwrap().count(), 1);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = || fs::metadata(&archivo).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo(), 0o600);
        fs::set_permissions(&archivo, fs::Permissions::from_mode(0o644)).unwrap();
        llavero.leer().unwrap();
        assert_eq!(modo(), 0o600);
    }
}

#[test]
fn una_llave_danada_se_dice_y_no_se_crea_otra() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("datos").join("g.db");
    let llavero = ArchivoDeLlave::junto_a(&base).unwrap();
    let archivo = dir.path().join("datos").join("g.db.llave");
    for largo in [0, 31, 33, 5000] {
        fs::write(&archivo, vec![b'x'; largo]).unwrap();
        let error = llave_o_nueva(&llavero).unwrap_err().to_string();
        assert!(error.contains("está dañada"), "{error}");
        assert!(!error.contains('/') && !error.contains("g.db"), "{error}");
        assert!(!error.contains("xx"), "{error}");
        assert_eq!(fs::read(&archivo).unwrap(), vec![b'x'; largo]);
    }
}
