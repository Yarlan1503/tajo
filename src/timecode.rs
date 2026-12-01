//! Conversión entre códigos de tiempo y milisegundos.

/// Interpreta segundos, minutos:segundos u horas:minutos:segundos.
pub fn parse(input: &str) -> Result<u64, &'static str> {
    const INVALIDO: &str = "Código de tiempo inválido";
    const DESBORDAMIENTO: &str = "El código de tiempo es demasiado grande";

    fn numero(s: &str) -> Result<u64, &'static str> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Se esperaban cifras en el código de tiempo");
        }
        s.parse()
            .map_err(|_| "El código de tiempo es demasiado grande")
    }

    let input = input.trim();
    let partes: Vec<&str> = input.split(':').collect();
    if partes.is_empty() || partes.len() > 3 {
        return Err(INVALIDO);
    }
    let segundos_fraccion = partes[partes.len() - 1];
    let mut fracciones = segundos_fraccion.split(['.', ',']);
    let segundos = numero(fracciones.next().ok_or(INVALIDO)?)?;
    let milisegundos = match fracciones.next() {
        Some(fraccion) => {
            if fraccion.is_empty() || fraccion.len() > 3 || fracciones.next().is_some() {
                return Err("La fracción debe tener entre 1 y 3 cifras");
            }
            let valor = numero(fraccion)?;
            valor
                * match fraccion.len() {
                    1 => 100,
                    2 => 10,
                    _ => 1,
                }
        }
        None => 0,
    };
    if partes.len() > 1 && segundos >= 60 {
        return Err("Los segundos deben ser menores que 60");
    }
    let minutos = if partes.len() > 1 {
        numero(partes[partes.len() - 2])?
    } else {
        0
    };
    if minutos >= 60 {
        return Err("Los minutos deben ser menores que 60");
    }
    let horas = if partes.len() == 3 {
        numero(partes[0])?
    } else {
        0
    };
    horas
        .checked_mul(3600)
        .and_then(|n| minutos.checked_mul(60).and_then(|m| n.checked_add(m)))
        .and_then(|n| n.checked_add(segundos))
        .and_then(|n| n.checked_mul(1000))
        .and_then(|n| n.checked_add(milisegundos))
        .ok_or(DESBORDAMIENTO)
}

/// Formatea milisegundos como HH:MM:SS.mmm; las horas pueden superar 99.
pub fn format(ms: u64) -> String {
    let horas = ms / 3_600_000;
    let minutos = (ms / 60_000) % 60;
    let segundos = (ms / 1000) % 60;
    let milisegundos = ms % 1000;
    format!("{horas:02}:{minutos:02}:{segundos:02}.{milisegundos:03}")
}

#[cfg(test)]
mod tests {
    use super::{format, parse};

    #[test]
    fn formatos_admitidos() {
        for (texto, esperado) in [
            ("0", 0),
            ("  12.3  ", 12_300),
            ("12,34", 12_340),
            ("12.345", 12_345),
            ("01:02", 62_000),
            ("1:02,003", 62_003),
            ("1:02:03.004", 3_723_004),
            ("60", 60_000),
            ("100:59:59.999", 363_599_999),
        ] {
            assert_eq!(parse(texto), Ok(esperado), "{texto:?}");
        }
    }

    #[test]
    fn rechaza_entradas_invalidas() {
        for texto in [
            "", " ", "+1", "-1", "1:-2", "1:60", "60:00", "1:60:00", "1:2:60", "1:2:3:4", ":1",
            "1:", "1::2", ".1", "1.", "1,", "1.1234", "1.2.3", "1,2.3", "1:2.3:4", "1 2", "١",
        ] {
            assert!(parse(texto).is_err(), "{texto:?}");
        }
    }

    #[test]
    fn limites_y_desbordamiento() {
        assert_eq!(parse("18446744073709551.615"), Ok(u64::MAX));
        assert!(parse("18446744073709551.616").is_err());
        assert!(parse("18446744073709551616").is_err());
        assert!(parse("18446744073709551615:00:00").is_err());
    }

    #[test]
    fn formato_canonico_y_vuelta() {
        for (ms, texto) in [
            (0, "00:00:00.000"),
            (1, "00:00:00.001"),
            (62_345, "00:01:02.345"),
            (3_723_004, "01:02:03.004"),
            (360_000_000, "100:00:00.000"),
        ] {
            assert_eq!(format(ms), texto);
            assert_eq!(parse(texto), Ok(ms));
        }
        assert_eq!(parse(&format(u64::MAX)), Ok(u64::MAX));
    }
}
