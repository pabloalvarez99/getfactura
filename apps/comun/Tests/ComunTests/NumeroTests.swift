import Testing

@testable import Comun

/// Los mismos casos de `crates/api/ui/ejemplos/formato.test.mjs`: si cambia uno, cambia el otro.
struct NumeroTests {
    private func sirve(_ texto: String, _ valor: String, _ decimales: Int = 4) {
        #expect(Numero.leer(texto, decimales: decimales) == .valor(valor), "«\(texto)»")
    }

    private func falla(_ texto: String, _ pistas: String..., decimales: Int = 4) {
        guard case .error(let problema) = Numero.leer(texto, decimales: decimales) else {
            Issue.record("«\(texto)» no debe dar un valor")
            return
        }
        #expect(pistas.contains { problema.contains($0) }, "«\(texto)»: \(problema)")
    }

    @Test func cincuentaMilNuncaEsCincuenta() {
        sirve("50.000", "50000")
        sirve("50000", "50000")
        sirve("50,000", "50")
        falla("50.00", "50,00")
        #expect(Numero.dinero("50000", moneda: "CLP") == "$50.000")
    }

    @Test func puntosDeMilesYComaDecimal() {
        sirve("1.500,5", "1500.5")
        sirve("1500,5", "1500.5")
        sirve("1500", "1500")
        sirve("1.234.567", "1234567")
        sirve("0,5", "0.5")
        sirve(",5", "0.5")
        sirve("0", "0")
        sirve("  3 ", "3")
        sirve("1.500", "1500")
        sirve("1,500", "1.5")
    }

    @Test func unPuntoQueNoSeparaMilesSePregunta() {
        falla("1.5", "1,5")
        falla("1500.5", "1500,5")
        falla("0.500", "0,500")
        falla("1.50", "1,50")
        falla("1.5000", "1,5000")
        falla("12.34.567", "miles")
        falla("1.500.5", "miles")
        falla("1,500.5", "miles")
        falla(".500", "miles", "coma")
    }

    @Test func unMontoSeEntiendeComoSeEscribeEnChile() {
        for texto in [
            "150.000", "$150.000", "$ 150.000", "150.000.-", "$150.000.-", "$ 150.000 .-", "150000.-",
            " $ 150.000 ", "\u{a0}$\u{a0}150.000\u{a0}", "\t$150.000.-\n",
        ] {
            #expect(Numero.leerMonto(texto) == .valor("150000"), "«\(texto)»")
        }
        #expect(Numero.leerMonto("$1.500,5") == .valor("1500.5"))
    }

    @Test func enUnMontoLoDudosoSeSiguePreguntando() {
        func falla(_ texto: String, _ pista: String) {
            guard case .error(let problema) = Numero.leerMonto(texto) else {
                Issue.record("«\(texto)» no debe dar un valor")
                return
            }
            #expect(problema.contains(pista), "«\(texto)»: \(problema)")
        }
        falla("$1.5", "1,5")
        falla("150.00.-", "150,00")
        falla("$", "Escribe")
        falla(".-", "Escribe")
        for texto in [
            "$$150", "150$", "-$150", "$-150", "150-", "150.000.-.-", "150 000", "US$150", "150.000 pesos",
        ] {
            falla(texto, "solo números")
        }
    }

    @Test func enUnMontoComaYTresCifrasSePregunta() {
        for (texto, pistas) in [
            ("150,000", ["¿Quisiste escribir 150.000?"]), ("$ 150,000.-", ["¿Quisiste escribir 150.000?"]),
            ("1,250", ["1.250", "1,2500"]), ("1500,000", ["1.500.000"]),
            // También con puntos antes.
            ("1.500,000", ["¿Quisiste escribir 1.500.000?"]),
            ("150.000,000", ["¿Quisiste escribir 150.000.000?"]),
            ("$1.500,125", ["1.500.125", "1.500,1250"]),
            ("12.34,567", ["Los miles van con punto y los decimales con coma"]),
        ] {
            guard case .error(let problema) = Numero.leerMonto(texto) else {
                Issue.record("«\(texto)» no debe dar un valor")
                continue
            }
            for pista in pistas { #expect(problema.contains(pista), "«\(texto)»: \(problema)") }
        }
        for (texto, valor) in [
            ("1.500,1250", "1500.125"), ("1.500,00", "1500"), ("0,000", "0"), ("0,125", "0.125"), (",125", "0.125"), ("1,2500", "1.25"),
            ("1,25", "1.25"), ("1,5", "1.5"),
        ] {
            #expect(Numero.leerMonto(texto) == .valor(valor), "«\(texto)»")
        }
        // 1,250 kilos es normal.
        sirve("1,250", "1.25")
    }

    @Test func unMontoGuardadoSeVuelveALeerIgual() {
        for valor in [
            "150.125", "1.125", "0.125", "1500.125", "1234567.125", "150.1255", "150.12", "150", "150000", "0",
        ] {
            #expect(Numero.leerMonto(Numero.mostrarMonto(valor)) == .valor(valor))
        }
        #expect(Numero.mostrarMonto("150.125") == "150,1250")
        #expect(Numero.mostrarMonto("1500.125") == "1.500,1250")
    }

    @Test func enUnaCantidadElSignoPesoNoVa() {
        falla("$3", "solo números")
        falla("3.-", "solo números")
    }

    @Test func loQueNoEsUnNumeroSeRechaza() {
        falla("", "Escribe")
        falla("   ", "Escribe")
        falla("abc", "solo números")
        falla("-5", "solo números")
        falla("1e3", "solo números")
        falla("1 500", "solo números")
        falla("٣", "solo números")
        falla("1,2,3", "una sola coma")
        falla("5,", "después de la coma")
        falla(",", "después de la coma")
        falla(".", "miles", "coma")
    }

    @Test func losDecimalesDeMasSonUnError() {
        sirve("1,2345", "1.2345")
        falla("1,23456", "4 decimales")
        falla("10,555", "2 decimales", decimales: 2)
        falla("100,5", "sin decimales", decimales: 0)
        sirve("100", "100", 0)
    }

    @Test func cerosSobrantes() {
        sirve("007", "7")
        sirve("3,00", "3")
        sirve("1,50", "1.5")
        sirve("100,0", "100", 0)
    }

    @Test func losGrandesNoPierdenDigitos() {
        sirve("9.999.999.999,9999", "9999999999.9999")
        #expect(Numero.mostrar("9999999999989999.0001") == "9.999.999.999.989.999,0001")
    }

    @Test func mostrarYVolverALeerDaLoMismo() {
        for valor in [
            "0", "0.5", "7", "999", "1000", "1500.5", "999999.9999", "9999999999.9999",
        ] {
            sirve(Numero.mostrar(valor), valor)
        }
    }

    @Test func dinero() {
        #expect(Numero.mostrar("1500.5") == "1.500,5")
        #expect(Numero.dinero("67807", moneda: "CLP") == "$67.807")
        #expect(Numero.dinero("0", moneda: "CLP") == "$0")
        #expect(Numero.dinero("1500.50", moneda: "USD") == "USD 1.500,50")
    }

    /// Lo que muestra el campo después de cada tecla es justo lo que mandó: no hay nada que reescribirle.
    @Test func mientrasSeEscribeElCampoNoCambia() {
        for campo in ["", "1", "1500", "150000", "15000", "98150000", "150000000000", "1.5", "150.5", "$ 1.500"] {
            #expect(Numero.paraEscribir(Numero.alEscribir(campo)) == campo)
        }
        #expect(Numero.alEscribir("150000") == "150.000")
        #expect(Numero.paraEscribir("150.000") == "150000")
        #expect(Numero.paraEscribir("1.500,50") == "1.500,50")
    }

    /// Lo pegado no se adivina, sea lo que sea que había: se pregunta después.
    @Test func loPegadoQuedaComoViene() {
        for pegado in ["1.5", "150.5", "12.50", "12.5", "15.00", "150.00000", "1500,5", "1.500.", "$ 1.500"] {
            #expect(Numero.alEscribir(pegado) == pegado)
        }
    }
}
