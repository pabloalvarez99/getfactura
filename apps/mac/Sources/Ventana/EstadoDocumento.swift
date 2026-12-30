import Comun
import Foundation
import Observation
import PDFKit

/// Un documento ya hecho, con su PDF a la vista. No se edita: se corrige o se anula con una nota.
@MainActor
@Observable
final class EstadoDocumento {
    private(set) var documento: DocumentoHecho
    private(set) var pdf: ArchivoDelDocumento?
    /// Lo mismo, para mirarlo.
    private(set) var hojas: PDFDocument?
    /// Por qué no se ve el PDF. Guardar un archivo no la borra.
    private(set) var fallaDelPdf: String?
    /// No se pudo guardar un archivo.
    private(set) var falla: String?
    private(set) var guardado: String?
    /// Las pruebas esperan aquí el PDF.
    @ObservationIgnored private(set) var cargando: Task<Void, Never>?

    private let puente: Puente
    private let empresa: String

    init(documento: DocumentoHecho, puente: Puente, empresa: String) {
        self.documento = documento
        self.puente = puente
        self.empresa = empresa
        cargar()
    }

    var sePuedeCorregir: Bool { documento.llevaNota }

    func cargar() {
        fallaDelPdf = nil
        falla = nil
        cargando = Task {
            do {
                // Desde que se hizo la lista pudo anularlo una nota.
                documento = try await puente.hecho(empresa: empresa, id: documento.id)
                let leido = try await puente.pdf(empresa: empresa, id: documento.id)
                pdf = leido
                hojas = PDFDocument(data: leido.contenido)
                if (hojas?.pageCount ?? 0) == 0 {
                    hojas = nil
                    fallaDelPdf = "El PDF no se puede mostrar aquí. Guárdalo y ábrelo con otra app."
                }
            } catch {
                fallaDelPdf = (error as? ErrorPuente ?? .interno).message
            }
        }
    }

    /// `nil` si no se pudo leer: `falla` dice por qué.
    func leerXml() async -> ArchivoDelDocumento? {
        do {
            return try await puente.xml(empresa: empresa, id: documento.id)
        } catch {
            falla = (error as? ErrorPuente ?? .interno).message
            return nil
        }
    }

    /// Donde eligió la persona. Si ya había uno, el panel del sistema preguntó antes.
    func guardar(_ archivo: ArchivoDelDocumento, en lugar: URL) {
        falla = nil
        guardado = nil
        do {
            try archivo.contenido.write(to: lugar, options: .atomic)
            guardado = "Quedó guardado como «\(lugar.lastPathComponent)»."
        } catch {
            falla = "No se pudo guardar «\(lugar.lastPathComponent)». Prueba en otra carpeta."
        }
    }
}
