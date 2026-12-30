import Comun
import SwiftUI

/// Los borradores de la empresa. Es donde parte la app.
struct VistaLista: View {
    let lista: EstadoBusqueda<BorradorResumido>
    let letra: Letra
    let empresa: String
    let hayDescartados: Bool
    /// La cuenta tiene más de una empresa y aquí se usa la primera.
    let hayMasEmpresas: Bool
    let alAbrir: (String) -> Void
    let alCrear: () -> Void
    let alVerMisDatos: () -> Void
    /// `nil` en la ventana de siempre: ahí no hay documentos.
    let alVerDocumentos: (() -> Void)?

    static let misDatos = "Mis datos"
    private let estados = EstadoDeBorrador.allCases

    private enum Foco: Hashable { case buscar }
    @FocusState private var foco: Foco?

    init(
        lista: EstadoBusqueda<BorradorResumido>, letra: Letra, empresa: String,
        hayDescartados: Bool, hayMasEmpresas: Bool,
        alAbrir: @escaping (String) -> Void, alCrear: @escaping () -> Void,
        alVerMisDatos: @escaping () -> Void, alVerDocumentos: (() -> Void)? = nil
    ) {
        self.lista = lista
        self.letra = letra
        self.empresa = empresa
        self.hayDescartados = hayDescartados
        self.hayMasEmpresas = hayMasEmpresas
        self.alAbrir = alAbrir
        self.alCrear = alCrear
        self.alVerMisDatos = alVerMisDatos
        self.alVerDocumentos = alVerDocumentos
    }

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                HStack {
                    Text(empresa).font(letra.fuente(.title2, .semibold))
                    Button(action: alVerMisDatos) { Rotulo(Self.misDatos, letra) }
                        .background(Marca(nombre: Self.misDatos))
                    Spacer()
                    Button(action: alCrear) { Rotulo("Borrador nuevo", letra) }
                        .buttonStyle(.borderedProminent)
                        .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
                }
                if let alVerDocumentos {
                    Button(action: alVerDocumentos) { Rotulo(VistaDocumentos.titulo, letra) }
                        .background(Marca(nombre: VistaDocumentos.titulo))
                }
                if hayMasEmpresas {
                    Text("Tienes más de una empresa. Por ahora, esta ventana usa solo la primera.")
                        .fixedSize(horizontal: false, vertical: true)
                }
                CampoTexto(
                    nombre: "Buscar por cliente, RUT o lo que vendiste", letra: letra, foco: $foco, cual: .buscar,
                    texto: Binding(get: { lista.buscar }, set: { lista.escribir(buscar: $0) })
                )
                .onSubmit {
                    if let cual = lista.elDeEnter { alAbrir(cual.id) }
                }
                .modifier(
                    FlechasDelBuscador(busqueda: lista) {
                        "\($0.cliente?.nombre ?? "Sin cliente"), \($0.vendido ?? "sin ítems")"
                    })
                HStack {
                    Text("Mostrar").accessibilityHidden(true)
                    // El 0 es sin filtro; después, uno por estado.
                    ListaParaElegir(
                        nombre: "Mostrar",
                        opciones: ["Todos, menos los descartados"] + estados.map(\.nombre),
                        elegida: lista.estado.flatMap { estados.firstIndex(of: $0) }.map { $0 + 1 } ?? 0,
                        letra: letra.letraDeCampo, alto: letra.altoDeCampo + 6,
                        alElegir: { lista.mostrar(estado: $0 == 0 ? nil : estados[$0 - 1]) })
                }
            }
            .font(letra.fuente(.body))
            .padding(letra.margen)
            Divider()
            AvisoDeDemora(texto: lista.cargando ? "Buscando…" : nil, letra: letra)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, letra.margen)
            filas
            if lista.pagina > 1 || lista.hayMas {
                Divider()
                paginas
            }
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .task { foco = .buscar }
    }

    @ViewBuilder private var filas: some View {
        if let falla = lista.falla {
            aviso {
                LineaAviso(texto: falla, tono: .atencion, letra: letra)
                Button {
                    lista.cargar()
                } label: {
                    Rotulo("Reintentar", letra)
                }
            }
        } else if lista.datos.isEmpty {
            aviso {
                if !lista.cargando {
                    Text(lista.porQueVacia(hayDescartados: hayDescartados))
                }
            }
        } else {
            ScrollViewReader { lector in
                List(lista.datos) { borrador in
                    Button {
                        alAbrir(borrador.id)
                    } label: {
                        fila(borrador)
                    }
                    .buttonStyle(.plain)
                    .modifier(FilaMarcada(marcada: lista.marcado == borrador.id))
                }
                .onChange(of: lista.marcado) {
                    if let cual = lista.marcado { lector.scrollTo(cual) }
                }
            }
        }
    }

    private func aviso(@ViewBuilder _ contenido: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.6) { contenido() }
            .font(letra.fuente(.body))
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .padding(letra.margen)
    }

    private func fila(_ borrador: BorradorResumido) -> some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            HStack(alignment: .firstTextBaseline) {
                Text(borrador.cliente?.nombre ?? "Sin cliente")
                    .font(letra.fuente(.headline, .semibold))
                Spacer()
                Text(Numero.dinero(borrador.total, moneda: borrador.moneda))
                    .font(letra.fuente(.headline, .semibold))
                    .monospacedDigit()
            }
            HStack(spacing: 0) {
                Text(borrador.vendido ?? "Sin ítems").lineLimit(1).truncationMode(.tail)
                Text(borrador.otros).fixedSize()
            }
            .font(letra.fuente(.body))
            Text("\(borrador.estado.nombre) · \(borrador.fecha.map(Fecha.mostrar) ?? "Sin fecha")")
                .font(letra.fuente(.body))
                .foregroundStyle(.secondary)
        }
        .padding(letra.margen / 4)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var paginas: some View {
        HStack {
            Text("Página \(lista.pagina)")
            Spacer()
            if lista.pagina > 1 {
                Button {
                    lista.pasar(a: lista.pagina - 1)
                } label: {
                    Rotulo("Página anterior", letra)
                }
            }
            if lista.hayMas {
                Button {
                    lista.pasar(a: lista.pagina + 1)
                } label: {
                    Rotulo("Página siguiente", letra)
                }
            }
        }
        .font(letra.fuente(.body))
        .padding(letra.margen)
        .disabled(lista.cargando)
    }
}

extension EstadoBusqueda where Dato == BorradorResumido {
    /// Qué se dice sin ninguna fila a la vista. Solo lo que se sabe.
    func porQueVacia(hayDescartados: Bool) -> String {
        if pagina > 1 { return "En esta página ya no hay borradores. Vuelve a la anterior." }
        if !buscar.sinOrillas.isEmpty {
            return "Nada calza con lo que buscas. Prueba con otra palabra o RUT."
                + (estado == nil
                    ? " Los descartados no se están mostrando: para verlos, elige «Descartado» en «Mostrar»."
                    : "")
        }
        if let estado { return "No hay ninguno en «\(estado.nombre)». Elige otra opción en «Mostrar»." }
        return hayDescartados
            ? "Todos tus borradores están descartados. Para verlos, elige «Descartado» en «Mostrar»."
            : "Todavía no tienes borradores. Usa el botón «Borrador nuevo»: el cliente se puede crear ahí mismo."
    }
}
