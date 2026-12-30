import Comun
import SwiftUI

/// Un borrador de la empresa.
struct VistaEditor: View {
    let estado: EstadoEditor
    let letra: Letra
    let alVolver: () -> Void
    let alCrearCliente: () -> Void
    let alVerCliente: () -> Void
    let alVerMisDatos: () -> Void
    let alDescartar: () -> Void
    let alVerPrevia: () -> Void
    /// `nil` en la ventana de siempre: ahí no se hacen documentos.
    let alHacerDocumento: (() -> Void)?

    private enum Foco: Hashable {
        case linea(EstadoEditor.Lugar)
        case buscar
    }

    @FocusState private var foco: Foco?

    init(
        estado: EstadoEditor, letra: Letra,
        alVolver: @escaping () -> Void, alCrearCliente: @escaping () -> Void,
        alVerCliente: @escaping () -> Void, alVerMisDatos: @escaping () -> Void,
        alDescartar: @escaping () -> Void, alVerPrevia: @escaping () -> Void,
        alHacerDocumento: (() -> Void)? = nil
    ) {
        self.estado = estado
        self.letra = letra
        self.alVolver = alVolver
        self.alCrearCliente = alCrearCliente
        self.alVerCliente = alVerCliente
        self.alVerMisDatos = alVerMisDatos
        self.alDescartar = alDescartar
        self.alVerPrevia = alVerPrevia
        self.alHacerDocumento = alHacerDocumento
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: letra.margen) {
                    HStack {
                        Button(action: alVolver) { Rotulo("Volver a la lista", letra) }
                        Spacer(minLength: 0)
                        Button(action: alVerPrevia) {
                            Rotulo(
                                estado.visto == nil || estado.sinGuardar
                                    ? "Guardar y ver vista previa" : "Vista previa", letra)
                        }
                        .disabled(estado.aviso == .guardando)
                    }
                    .font(letra.fuente(.body))
                    Group {
                        items
                        cliente
                        fecha
                    }
                    .disabled(estado.cambiando)
                    if let texto = estado.loQueNoSeVe {
                        Text(texto)
                            .font(letra.fuente(.body))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    faltantes
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(letra.margen)
            }
            Divider()
            pie
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .task {
            if estado.seEscribe, let primera = estado.lineas.first {
                foco = .linea(.init(linea: primera.id, campo: .descripcion))
            }
        }
        .onChange(of: foco) { antes, ahora in
            if case .linea(let lugar) = antes { estado.salir(de: lugar) }
            if case .linea(let lugar) = ahora { estado.lineaActiva = lugar.linea }
        }
        // Solo al guardar: lo que se marca al salir de un campo no trae de vuelta a la persona.
        .onChange(of: estado.aviso) { _, aviso in
            if case .noGuardado = aviso, let malo = estado.primerError { foco = .linea(malo) }
        }
    }

    // MARK: ítems

    private var items: some View {
        VStack(alignment: .leading, spacing: letra.margen) {
            ForEach(Array(estado.lineas.enumerated()), id: \.element.id) { lugar, linea in
                VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                    if estado.lineas.count > 1 {
                        HStack {
                            Text("Ítem \(lugar + 1)").font(letra.fuente(.headline, .semibold))
                            Spacer()
                            if estado.seEscribe {
                                Button {
                                    estado.quitarLinea(linea.id)
                                } label: {
                                    Rotulo("Quitar", letra)
                                }
                                .font(letra.fuente(.body))
                                .accessibilityLabel("Quitar ítem \(lugar + 1)")
                            }
                        }
                    }
                    campo("Qué vendiste", "Asesoría", linea, .descripcion)
                        .onSubmit {
                            foco = .linea(.init(linea: linea.id, campo: .precio))
                        }
                    HStack(alignment: .top, spacing: letra.margen * 0.6) {
                        campo(linea.exento ? "Precio" : "Precio sin IVA", "150.000", linea, .precio)
                            .onSubmit { Task { await estado.enter() } }
                        campo("Cantidad", "1", linea, .cantidad)
                            .onSubmit { Task { await estado.enter() } }
                    }
                    if estado.seEscribe || linea.exento {
                        SinIvaExento(
                            marcado: linea.exento,
                            item: estado.lineas.count > 1 ? "Ítem \(lugar + 1)" : nil, letra: letra
                        ) { estado.marcar(exento: $0, en: linea.id) }
                        .disabled(!estado.seEscribe)
                    }
                    if estado.seEscribe, linea.iva.ocupaLugar(con: linea.precio) {
                        IvaDelPrecio(
                            iva: linea.iva, precio: linea.precio,
                            sePuede: estado.sePuedeQuitarIva(linea), cadaUno: estado.cadaUno(linea),
                            item: estado.lineas.count > 1 ? "Ítem \(lugar + 1)" : nil,
                            conEsc: estado.escEsDelIva, letra: letra,
                            alQuitar: { estado.quitarIva(de: linea.id) },
                            alElegir: { estado.elegir(neto: $0, en: linea.id) },
                            alDeshacer: { estado.deshacerIva(de: linea.id) },
                            alCancelar: { estado.noQuitarIva(de: linea.id) })
                    }
                    if let rebaja = estado.rebaja(de: linea.id) {
                        Text(rebaja).font(letra.fuente(.body)).foregroundStyle(.secondary)
                    }
                }
            }
            if estado.seEscribe {
                Button {
                    // El campo tiene que existir antes de recibir el foco.
                    if let nueva = estado.agregarLinea() {
                        Task { foco = .linea(.init(linea: nueva, campo: .descripcion)) }
                    }
                } label: {
                    Rotulo("Agregar ítem", letra)
                }
                .font(letra.fuente(.body))
                .disabled(estado.lineas.count >= EstadoEditor.maximoDeItems)
            }
        }
    }

    private func campo(
        _ nombre: String, _ ejemplo: String, _ linea: EstadoEditor.Linea,
        _ campo: EstadoEditor.Campo
    ) -> some View {
        let lugar = EstadoEditor.Lugar(linea: linea.id, campo: campo)
        return CampoTexto(
            nombre: nombre, ejemplo: ejemplo, error: estado.errores[lugar], letra: letra,
            foco: $foco, cual: .linea(lugar),
            texto: Binding(get: { estado.texto(lugar) }, set: { estado.escribir(lugar, $0) })
        )
        .disabled(!estado.seEscribe)
    }

    // MARK: cliente, fecha y lo que falta

    private var cliente: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.4) {
            if let elegido = estado.cliente {
                Text("Cliente").font(letra.fuente(.headline, .semibold))
                Text("\(elegido.nombre) · RUT \(Rut.mostrar(elegido.identificador))")
                    .font(letra.fuente(.body))
                    .fixedSize(horizontal: false, vertical: true)
            } else if !estado.seEscribe {
                Text("Sin cliente").font(letra.fuente(.body))
            }
            if estado.seEscribe {
                if estado.eligiendoCliente {
                    eleccion
                } else {
                    HStack {
                        Button {
                            estado.cambiarCliente()
                            Task { foco = .buscar }
                        } label: {
                            Rotulo("Cambiar cliente", letra)
                        }
                        Button(action: alVerCliente) { Rotulo("Editar sus datos", letra) }
                    }
                    .font(letra.fuente(.body))
                }
            }
        }
    }

    private var eleccion: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.4) {
            if estado.clientes.noHayNada {
                Text("Todavía no tienes clientes. Crea el primero aquí mismo.")
                    .foregroundStyle(.secondary)
                    .font(letra.fuente(.body))
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                buscador
            }
            HStack {
                Button(action: alCrearCliente) { Rotulo("Crear cliente", letra) }
                if estado.cliente != nil {
                    Button {
                        estado.noCambiarCliente()
                    } label: {
                        Rotulo("Cancelar", letra)
                    }
                    .keyboardShortcut(estado.escEsDelCliente ? KeyboardShortcut.cancelAction : nil)
                }
            }
            .font(letra.fuente(.body))
        }
        .task { estado.clientes.cargar() }
    }

    private var buscador: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.4) {
            // Sin aire entre los dos: el aviso no ocupa lugar mientras no sale.
            VStack(alignment: .leading, spacing: 0) {
                CampoTexto(
                    nombre: "Buscar cliente por nombre o RUT", letra: letra, foco: $foco, cual: .buscar,
                    texto: Binding(
                        get: { estado.clientes.buscar }, set: { estado.clientes.escribir(buscar: $0) })
                )
                .onSubmit {
                    if let cual = estado.clientes.elDeEnter { estado.elegir(cual) }
                }
                .modifier(
                    FlechasDelBuscador(busqueda: estado.clientes, aLaVista: Self.clientesALaVista) {
                        $0.nombre
                    })
                AvisoDeDemora(
                    texto: estado.clientes.cargando ? "Buscando clientes…" : nil, letra: letra)
            }
            if let falla = estado.clientes.falla {
                LineaAviso(texto: falla, tono: .atencion, letra: letra)
                Button {
                    estado.clientes.cargar()
                } label: {
                    Rotulo("Reintentar", letra)
                }
                .font(letra.fuente(.body))
            } else if estado.clientes.datos.isEmpty, estado.clientes.estaFiltrando, !estado.clientes.cargando {
                Text("Nada calza con lo que buscas. Prueba con otro nombre o RUT.")
                    .foregroundStyle(.secondary)
                    .font(letra.fuente(.body))
                    .fixedSize(horizontal: false, vertical: true)
            }
            ForEach(estado.clientes.datos.prefix(Self.clientesALaVista)) { dato in
                Button {
                    estado.elegir(dato)
                } label: {
                    Rotulo("\(dato.nombre) · RUT \(Rut.mostrar(dato.identificador))", letra)
                }
                .font(letra.fuente(.body))
                .modifier(FilaMarcada(marcada: estado.clientes.marcado == dato.id))
            }
            if estado.clientes.datos.count > Self.clientesALaVista {
                Text("Hay más clientes: escribe parte del nombre o del RUT.")
                    .foregroundStyle(.secondary)
                    .font(letra.fuente(.body))
            }
        }
    }

    private static let clientesALaVista = 5

    @ViewBuilder private var fecha: some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            Text("Fecha").font(letra.fuente(.headline, .semibold)).accessibilityHidden(true)
            if let texto = estado.fecha, !estado.seEscribe {
                Text(Fecha.mostrar(texto)).font(letra.fuente(.body))
            } else if let texto = estado.fecha, let dia = Fecha.leer(texto) {
                CampoDeFecha(
                    nombre: "Fecha", dia: dia, letra: letra.letraDeCampo,
                    alto: letra.altoDeCampo + 6, alElegir: { estado.poner(fecha: Fecha.texto($0)) })
            } else {
                HStack {
                    Text("Sin fecha").font(letra.fuente(.body))
                    if estado.seEscribe {
                        Button {
                            estado.poner(fecha: Fecha.hoy())
                        } label: {
                            Rotulo("Poner la de hoy", letra)
                        }
                        .font(letra.fuente(.body))
                    }
                }
            }
        }
    }

    @ViewBuilder private var faltantes: some View {
        // El resumen y los botones van en el pie: aquí, cuáles son.
        if !estado.faltantes.isEmpty {
            VStack(alignment: .leading, spacing: letra.margen / 5) {
                Text("Lo que falta para completarlo").font(letra.fuente(.headline, .semibold))
                ForEach(estado.faltantes, id: \.campo) { falta in
                    Text("• \(falta.mensaje)").font(letra.fuente(.body))
                }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func falta(a quien: String) -> Bool {
        estado.faltantes.contains { $0.campo.hasPrefix("\(quien).") }
    }

    /// Se ve sin deslizar, y lleva directo a donde se arregla.
    @ViewBuilder private var resumenDeLoQueFalta: some View {
        let cuantos = estado.faltantes.count
        if cuantos > 0 {
            let dato = cuantos == 1 ? "falta 1 dato" : "faltan \(cuantos) datos"
            VStack(alignment: .leading, spacing: letra.margen * 0.4) {
                LineaAviso(
                    texto: estado.estado == .completo
                        ? "Está marcado como completo, pero ahora le \(dato)."
                        : "Para completarlo \(dato).",
                    tono: .atencion, letra: letra, callado: true)
                // Con la letra grande no caben al lado.
                ViewThatFits(in: .horizontal) {
                    HStack { botonesDeLoQueFalta }
                    VStack(alignment: .leading) { botonesDeLoQueFalta }
                }
                .font(letra.fuente(.body))
            }
        }
    }

    @ViewBuilder private var botonesDeLoQueFalta: some View {
        if falta(a: "empresa") {
            Button(action: alVerMisDatos) { Rotulo(Self.irAMisDatos, letra) }
                .background(Marca(nombre: Self.irAMisDatos))
        }
        if falta(a: "cliente") {
            Button(action: alVerCliente) { Rotulo(Self.irAlCliente, letra) }
                .background(Marca(nombre: Self.irAlCliente))
        }
    }

    static let hacerDocumento = "Hacer documento de prueba"
    static let irAMisDatos = "Ir a los datos de mi empresa"
    static let irAlCliente = "Ir a los datos del cliente"

    // MARK: el pie, siempre a la vista

    private var pie: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.6) {
            resumenDeLoQueFalta
            HStack(alignment: .firstTextBaseline) {
                Text(estado.totales?.titulo ?? "Total con IVA").font(letra.fuente(.headline, .semibold))
                Spacer()
                Text(estado.totales.map { Numero.dinero($0.total, moneda: $0.moneda) } ?? "—")
                    .font(letra.fuente(.title1, .bold))
                    .monospacedDigit()
                    .accessibilityLabel(
                        estado.totales.map { Numero.dinero($0.total, moneda: $0.moneda) }
                            ?? "Sin calcular")
            }
            .accessibilityElement(children: .combine)
            if let totales = estado.totales {
                Text(totales.detalle.joined(separator: " · "))
                    .font(letra.fuente(.body))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            } else if let porQue = estado.total.porQueNo {
                Text(porQue).font(letra.fuente(.body)).foregroundStyle(.secondary)
            }
            LineaAviso(texto: aviso.texto, tono: aviso.tono, letra: letra, callado: aviso.callado)
            if let texto = estado.paraQueCompletar {
                Text(texto).font(letra.fuente(.body)).foregroundStyle(.secondary)
            }
            if let alHacerDocumento, estado.estado != .descartado {
                Button(action: alHacerDocumento) { Rotulo(Self.hacerDocumento, letra) }
                    .buttonStyle(.borderedProminent)
                    .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
                    .font(letra.fuente(.body))
                    .background(Marca(nombre: Self.hacerDocumento))
                    .disabled(estado.aviso == .guardando)
            }
            HStack {
                // Lejos del botón principal, para no apretarlo sin querer.
                if estado.sePuedeDescartar {
                    Button(role: .destructive, action: alDescartar) { Rotulo("Descartar", letra) }
                }
                Spacer(minLength: 0)
                botones
            }
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
            .font(letra.fuente(.body))
            .disabled(estado.aviso == .guardando)
        }
        .padding(letra.margen)
        .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private var botones: some View {
        if case .otroCambio = estado.aviso {
            // Ninguno es el de Enter: hay que elegir a propósito.
            Button {
                estado.usarLoGuardado()
            } label: {
                Rotulo("Usar lo guardado", letra)
            }
            Button {
                Task { await estado.guardarLoMio() }
            } label: {
                Rotulo("Guardar lo mío", letra)
            }
        } else if estado.estado == .completo {
            Button {
                Task { await estado.cambiarEstado(a: .borrador) }
            } label: {
                Rotulo("Volver a editar", letra)
            }
        } else if estado.seEscribe {
            if estado.sePuedeCompletar {
                Button {
                    Task { await estado.completar() }
                } label: {
                    Rotulo("Marcar como completo", letra)
                }
            }
            Button(action: guardar) { Rotulo("Guardar borrador", letra) }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(enterPasa ? nil : KeyboardShortcut.defaultAction)
                .disabled(estado.aviso == .guardado)
        }
    }

    /// Desde «Qué vendiste» Enter pasa al precio, y al buscar elige: ahí no es el botón de Enter.
    /// Tampoco con un total por elegir.
    private var enterPasa: Bool {
        if estado.eligiendoIva { return true }
        return switch foco {
        case .linea(let lugar): lugar.campo == .descripcion
        case .buscar: true
        case nil: false
        }
    }

    private func guardar() { Task { await estado.guardar() } }

    private var aviso: (texto: String, tono: LineaAviso.Tono, callado: Bool) {
        switch estado.aviso {
        case .nuevo: ("Escribe qué vendiste y su precio. Enter guarda.", .tranquilo, true)
        case .sinGuardar: ("Cambios sin guardar.", .tranquilo, true)
        case .guardando: ("Guardando…", .tranquilo, false)
        case .guardado: ("Guardado en este Mac.", .bien, false)
        case .noGuardado, .noSeSabe: (estado.aviso.falla ?? "", .atencion, false)
        case .otroCambio(let actual): (Self.otroCambio(actual.estado), .atencion, false)
        }
    }

    /// Qué pasó en la otra ventana, y qué hace «Guardar lo mío».
    private static func otroCambio(_ estado: EstadoDeBorrador) -> String {
        let sigue = "Lo que escribiste sigue aquí. "
        return switch estado {
        case .borrador:
            "No quedó guardado: este borrador cambió por otro lado. \(sigue)Elige con cuál te quedas."
        case .completo:
            "No quedó guardado: en otra ventana se marcó como completo. \(sigue)"
                + "«Guardar lo mío» lo vuelve a borrador, con lo tuyo."
        case .descartado:
            "No quedó guardado: en otra ventana se descartó. \(sigue)"
                + "«Guardar lo mío» lo guarda como un borrador nuevo."
        }
    }
}
