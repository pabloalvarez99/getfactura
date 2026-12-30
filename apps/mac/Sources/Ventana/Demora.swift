import Accessibility
import Comun
import SwiftUI

/// Lo que la persona está esperando. Si pasa de lo normal se le dice, y nada más: no se corta ni se
/// repite nada.
enum Espera: Equatable {
    /// Qué se lee: otra lectura es otra espera, y se cuenta de nuevo.
    case leer(String)
    case guardar
    /// Se pidió guardar con un respaldo ya andando: espera su turno.
    case guardarDespues
    case respaldar
    case revisar
    case recuperar

    /// La app no sabe si es el disco. Con muchos datos, respaldar y recuperar demoran sin nada malo.
    var siDemora: String {
        switch self {
        case .leer: "Está demorando más de lo normal. Puede ser el disco."
        case .guardar:
            "Está demorando más de lo normal. Puede ser el disco. Todavía no se sabe si quedó guardado: "
                + "si cierras igual, revísalo al abrir de nuevo. Lo que escribas mientras tanto se pierde."
        case .guardarDespues:
            "Primero tiene que terminar el respaldo, y con muchos datos es normal que demore. También "
                + "puede ser el disco. Todavía no se sabe si quedó guardado: si cierras igual, revísalo "
                + "al abrir de nuevo. Lo que escribas mientras tanto se pierde."
        case .respaldar: "Con muchos datos es normal que demore. También puede ser el disco."
        case .revisar:
            "Con muchos datos es normal que demore. También puede ser el disco. "
                + "Si cierras igual, tus datos no cambian."
        case .recuperar:
            "Con muchos datos es normal que demore. También puede ser el disco. Si cierras igual, al "
                + "abrir verás los datos de hoy o los del respaldo: revisa cuáles son. Si son los del "
                + "respaldo, lo de hoy queda además en una copia al lado: menú Archivo, «Mostrar lo que "
                + "tenía antes de recuperar»."
        }
    }

    var esGuardar: Bool { self == .guardar || self == .guardarDespues }

    /// Las demás se cierran como siempre. Respaldar tiene su propio «Cerrar igual».
    var frenaElCierre: Bool {
        switch self {
        case .guardar, .guardarDespues, .revisar, .recuperar: true
        case .leer, .respaldar: false
        }
    }
}

/// Una espera, y cuál guardado es.
struct Vuelta: Equatable {
    let espera: Espera
    let guardados: [Int?]
}

extension EstadoApp {
    var vuelta: Vuelta? { espera.map { Vuelta(espera: $0, guardados: guardados) } }
    var guardados: [Int?] { [ficha?.guardados, primero.guardados, editor?.guardados] }

    var espera: Espera? {
        switch recuperacion {
        case .revisando: return .revisar
        case .recuperando: return .recuperar
        case .porConfirmar, .termino, nil: break
        }
        // Lo que ya se guardaba al empezar el respaldo no lo espera.
        let guardar = respaldando && guardados != guardadosAlRespaldar ? Espera.guardarDespues : .guardar
        if ficha?.guardando == true { return guardar }
        switch pantalla {
        case .primero where primero.aviso == .guardando: return guardar
        case .editor(let editor) where editor.aviso == .guardando: return guardar
        default: break
        }
        if respaldando { return .respaldar }
        if let esperando { return .leer(esperando) }
        switch pantalla {
        case .primero: return primero.aviso == .abriendo ? .leer("getfactura") : nil
        case .lista:
            guard let lista, lista.cargando else { return nil }
            return .leer("la lista, \(lista.buscar)")
        case .editor(let editor):
            return editor.clientes.cargando ? .leer("los clientes, \(editor.clientes.buscar)") : nil
        }
    }

    var avisoDeDemora: String? {
        guard let demora else { return nil }
        guard demora.esGuardar, respaldando else { return demora.siDemora }
        return demora.siDemora + " El respaldo queda sin hacer, y puede quedar un archivo terminado en "
            + "«.a-medias» que no sirve."
    }
}

/// Se agrega al aviso de siempre. Dice qué se arriesga, y deja cerrar.
struct AvisoDeDemoraLarga: View {
    static let cerrarIgual = "Cerrar igual, demora"

    let app: EstadoApp
    let letra: Letra

    var body: some View {
        if let texto = app.avisoDeDemora {
            HStack(alignment: .firstTextBaseline) {
                LineaAviso(texto: texto, tono: .espera, letra: letra)
                if app.demora?.frenaElCierre == true {
                    Spacer(minLength: 0)
                    Button {
                        app.cerrarSinEsperar()
                    } label: {
                        Rotulo("Cerrar igual", letra)
                    }
                    .background(Marca(nombre: Self.cerrarIgual))
                    .font(letra.fuente(.body))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .onAppear { AccessibilityNotification.Announcement(texto).post() }
        }
    }
}

/// El botón rojo y ⌘Q, mientras algo demora. Es un cartel de macOS: VoiceOver lo lee entero al bajar, y
/// Esc sigue esperando. Va en la ventana y en cada hoja que puede demorar; baja desde la de adelante.
struct EligeSiCerrar: ViewModifier {
    @Bindable var app: EstadoApp
    /// Si es la de adelante.
    var toca = true

    func body(content: Content) -> some View {
        content.alert(
            "Todavía no termina",
            isPresented: Binding(
                get: { toca && app.eligeSiCerrar }, set: { if !$0 { app.eligeSiCerrar = false } })
        ) {
            // Sin uno de cancelar, macOS agrega el suyo: «Cancel», en inglés.
            Button("Seguir esperando", role: .cancel) {}
            Button("Cerrar igual", role: .destructive) { app.cerrarSinEsperar() }
        } message: {
            Text(app.avisoDeDemora ?? "")
        }
    }
}
