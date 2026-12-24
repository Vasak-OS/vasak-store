//! Ruteo de los deep-links `vsk-store://…` a una acción de navegación.
//!
//! A diferencia de `instancia_unica`, este módulo **no** se excluye de la
//! cobertura: es lógica pura —parsear una URL y decidir a qué pantalla lleva—,
//! sin nada de entorno. No toca ventanas, ni D-Bus, ni el sistema de archivos;
//! `analizar` es una función total de `&str` a `Option<AccionNavegacion>`, así
//! que se mide entera en el runner sin levantar el escritorio. El pegamento que
//! sí depende del entorno —emitir el evento, enfocar la ventana— vive en
//! `instancia_unica`, que es lo excluido.

use std::sync::Mutex;

use url::Url;

/// El esquema propio de la tienda. El crate `url` baja el esquema a minúscula al
/// parsear, así que la comparación contra esta constante es insensible a
/// mayúsculas sin esfuerzo extra.
const ESQUEMA: &str = "vsk-store";

/// La fuente por omisión de un detalle al que se llega con un solo segmento.
///
/// `vsk-store://app/<id>` —la forma que nombra el issue— no dice de qué fuente
/// viene el paquete; se asume el repositorio, que es el caso común.
const ORIGEN_POR_OMISION: &str = "repositorio";

/// Las fuentes de paquete válidas en un detalle con fuente explícita.
const ORIGENES: [&str; 4] = ["repositorio", "aur", "appimage", "local"];

/// A qué pantalla lleva un deep-link.
///
/// La forma —el `tag` y los nombres de las variantes en minúscula— la espeja el
/// frontend al recibir el evento `navegar-a`, así que cambiarla es un cambio de
/// contrato con la ventana.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum AccionNavegacion {
    /// El detalle de un paquete: `vsk-store://app/<origen>/<nombre>` o
    /// `vsk-store://app/<nombre>` (con origen `repositorio`).
    Detalle { origen: String, nombre: String },
    /// Una búsqueda: `vsk-store://buscar?q=<texto>`.
    Buscar { texto: String },
    /// Una categoría de descubrimiento: `vsk-store://categoria/<id>`.
    Categoria { id: String },
    /// Una de las secciones fijas: `descubrir`, `instaladas`,
    /// `actualizaciones`, `repositorios`.
    Seccion { nombre: String },
}

/// Lee una URL `vsk-store://…` y decide a qué pantalla lleva.
///
/// Función pura: cualquier esquema que no sea `vsk-store`, o una URL que no
/// parsea, o una forma que no reconocemos, devuelve `None`. No se intenta
/// adivinar ni corregir: un enlace roto no mueve la navegación.
pub fn analizar(url: &str) -> Option<AccionNavegacion> {
    let url = Url::parse(url).ok()?;

    if url.scheme() != ESQUEMA {
        return None;
    }

    // El host decide la acción. Para un esquema no especial, `host_str` es el
    // tramo entre `//` y la primera `/`: en `vsk-store://app/firefox` es `app`.
    match url.host_str()? {
        "app" => analizar_detalle(&url),
        "buscar" => analizar_buscar(&url),
        "categoria" => analizar_categoria(&url),
        "descubrir" | "instaladas" | "actualizaciones" | "repositorios" => {
            // Las secciones no llevan segmentos de path: `vsk-store://instaladas`.
            // Un segmento de más es una forma que no definimos.
            if segmentos(&url)?.is_empty() {
                Some(AccionNavegacion::Seccion {
                    nombre: url.host_str()?.to_string(),
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `vsk-store://app/<origen>/<nombre>` o `vsk-store://app/<nombre>`.
fn analizar_detalle(url: &Url) -> Option<AccionNavegacion> {
    let segs = segmentos(url)?;
    match segs.as_slice() {
        [origen, nombre] if ORIGENES.contains(&origen.as_str()) => {
            Some(AccionNavegacion::Detalle {
                origen: origen.clone(),
                nombre: nombre.clone(),
            })
        }
        [nombre] => Some(AccionNavegacion::Detalle {
            origen: ORIGEN_POR_OMISION.to_string(),
            nombre: nombre.clone(),
        }),
        _ => None,
    }
}

/// `vsk-store://buscar?q=<texto>`.
fn analizar_buscar(url: &Url) -> Option<AccionNavegacion> {
    // `query_pairs` percent-decodea solo, así que un `q=firefox%20esr` llega ya
    // como `firefox esr`.
    let texto = url
        .query_pairs()
        .find(|(clave, _)| clave == "q")
        .map(|(_, valor)| valor.into_owned())?;
    if texto.is_empty() {
        return None;
    }
    Some(AccionNavegacion::Buscar { texto })
}

/// `vsk-store://categoria/<id>`.
fn analizar_categoria(url: &Url) -> Option<AccionNavegacion> {
    match segmentos(url)?.as_slice() {
        [id] => Some(AccionNavegacion::Categoria { id: id.clone() }),
        _ => None,
    }
}

/// Los segmentos no vacíos del path, ya percent-decodeados, o `None` si alguno
/// no es UTF-8 válido.
///
/// `path_segments` del crate `url` **no** decodea: devuelve los tramos tal cual
/// vienen en la URL (`%20` sigue siendo `%20`). Hay que decodearlos a mano, a
/// diferencia de `query_pairs`, que sí decodea. Los tramos vacíos —que aparecen
/// con una barra final o una doble barra— se filtran.
///
/// Un tramo que no decodea a UTF-8 —un `%FF` suelto, por ejemplo— descarta el
/// enlace entero (`None`), no sólo ese tramo: tragarse el tramo roto convertiría
/// `app/aur/%FF` en `app/aur` de un segmento y rutearía a un paquete que nadie
/// pidió. Un enlace malformado no mueve la navegación.
fn segmentos(url: &Url) -> Option<Vec<String>> {
    let Some(partes) = url.path_segments() else {
        return Some(Vec::new());
    };
    partes
        .filter(|s| !s.is_empty())
        .map(|s| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8()
                .ok()
                .map(|cow| cow.into_owned())
        })
        // `collect` sobre `Option<String>` da `Option<Vec<String>>`: basta un
        // tramo que no decodea para que todo vuelva `None`.
        .collect()
}

/// Devuelve la primera acción que `analizar` acepte de entre los argumentos.
///
/// Así se filtran solos los argumentos que mete el motor —`--no-sandbox` y
/// compañía—: ninguno parsea como `vsk-store://…`, y lo que no es un deep-link
/// se descarta sin ruido.
pub fn de_argumentos<I: IntoIterator<Item = String>>(args: I) -> Option<AccionNavegacion> {
    args.into_iter().find_map(|arg| analizar(&arg))
}

/// La acción que llegó de una segunda instancia y todavía no recogió nadie.
///
/// Existe por la misma carrera que `RutasPendientes` en `vasak-text`: el aviso
/// de la segunda instancia se emite a la ventana, y un evento emitido **antes**
/// de que el frontend registre su `listen` no llega a nadie. Así que además de
/// emitir se guarda acá, y `enlace_de_apertura` la entrega cuando el frontend
/// pregunta.
#[derive(Default)]
pub struct EnlacePendiente(Mutex<Option<AccionNavegacion>>);

impl EnlacePendiente {
    /// Guarda la acción pendiente. Un `Mutex` envenenado no puede dejar la
    /// tienda sin rutear: lo peor que hay adentro es una acción de navegación,
    /// así que se ignora en silencio en vez de paniquear.
    pub fn guardar(&self, accion: AccionNavegacion) {
        if let Ok(mut guardada) = self.0.lock() {
            *guardada = Some(accion);
        }
    }

    /// Drena la acción pendiente: la devuelve y la deja vacía.
    pub fn tomar(&self) -> Option<AccionNavegacion> {
        self.0.lock().ok().and_then(|mut g| g.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detalle_con_origen_explicito() {
        assert_eq!(
            analizar("vsk-store://app/aur/yay"),
            Some(AccionNavegacion::Detalle {
                origen: "aur".to_string(),
                nombre: "yay".to_string(),
            })
        );
    }

    #[test]
    fn detalle_con_un_solo_segmento_asume_repositorio() {
        // La forma que nombra el issue: `vsk-store://app/<id>`.
        assert_eq!(
            analizar("vsk-store://app/firefox"),
            Some(AccionNavegacion::Detalle {
                origen: "repositorio".to_string(),
                nombre: "firefox".to_string(),
            })
        );
    }

    #[test]
    fn detalle_con_primer_segmento_que_no_es_origen_es_invalido() {
        // Dos segmentos pero el primero no es una fuente conocida: no es un
        // detalle `<origen>/<nombre>` válido.
        assert_eq!(analizar("vsk-store://app/raro/firefox"), None);
    }

    #[test]
    fn buscar_toma_el_parametro_q() {
        assert_eq!(
            analizar("vsk-store://buscar?q=editor"),
            Some(AccionNavegacion::Buscar {
                texto: "editor".to_string(),
            })
        );
    }

    #[test]
    fn buscar_percent_decodea_el_texto() {
        // `query_pairs` decodea solo: `%20` llega como espacio.
        assert_eq!(
            analizar("vsk-store://buscar?q=firefox%20esr"),
            Some(AccionNavegacion::Buscar {
                texto: "firefox esr".to_string(),
            })
        );
    }

    #[test]
    fn buscar_sin_q_o_vacio_es_invalido() {
        assert_eq!(analizar("vsk-store://buscar"), None);
        assert_eq!(analizar("vsk-store://buscar?q="), None);
    }

    #[test]
    fn categoria_de_un_segmento() {
        assert_eq!(
            analizar("vsk-store://categoria/juegos"),
            Some(AccionNavegacion::Categoria {
                id: "juegos".to_string(),
            })
        );
    }

    #[test]
    fn secciones_fijas_sin_segmentos() {
        for seccion in ["descubrir", "instaladas", "actualizaciones", "repositorios"] {
            assert_eq!(
                analizar(&format!("vsk-store://{seccion}")),
                Some(AccionNavegacion::Seccion {
                    nombre: seccion.to_string(),
                })
            );
        }
    }

    #[test]
    fn seccion_con_segmento_es_invalida() {
        assert_eq!(analizar("vsk-store://instaladas/algo"), None);
    }

    #[test]
    fn el_segmento_del_path_se_percent_decodea_a_mano() {
        // Comprobación empírica de que `path_segments` NO decodea y hay que
        // hacerlo nosotros: sin el decode manual, el nombre llegaría con `%2B`.
        assert_eq!(
            analizar("vsk-store://app/aur/c%2B%2B"),
            Some(AccionNavegacion::Detalle {
                origen: "aur".to_string(),
                nombre: "c++".to_string(),
            })
        );
    }

    #[test]
    fn el_esquema_es_insensible_a_mayusculas() {
        // El crate `url` baja el esquema a minúscula al parsear.
        assert!(analizar("VSK-STORE://instaladas").is_some());
    }

    #[test]
    fn otro_esquema_o_url_invalida_es_none() {
        assert_eq!(analizar("https://app/firefox"), None);
        assert_eq!(analizar("no es una url"), None);
        assert_eq!(analizar("vsk-store://desconocido"), None);
    }

    #[test]
    fn de_argumentos_devuelve_el_primero_valido_y_filtra_el_ruido() {
        let args = vec![
            "--no-sandbox".to_string(),
            "/ruta/que/no/es/enlace".to_string(),
            "vsk-store://app/firefox".to_string(),
            "vsk-store://instaladas".to_string(),
        ];
        assert_eq!(
            de_argumentos(args),
            Some(AccionNavegacion::Detalle {
                origen: "repositorio".to_string(),
                nombre: "firefox".to_string(),
            })
        );
    }

    #[test]
    fn de_argumentos_sin_enlaces_es_none() {
        assert_eq!(
            de_argumentos(vec!["--no-sandbox".to_string(), "x".to_string()]),
            None
        );
    }

    #[test]
    fn detalle_con_todos_los_origenes_validos() {
        for origen in ["repositorio", "aur", "appimage", "local"] {
            assert_eq!(
                analizar(&format!("vsk-store://app/{origen}/x")),
                Some(AccionNavegacion::Detalle {
                    origen: origen.to_string(),
                    nombre: "x".to_string(),
                })
            );
        }
    }

    #[test]
    fn detalle_sin_segmentos_o_con_demasiados_es_invalido() {
        assert_eq!(analizar("vsk-store://app"), None);
        assert_eq!(analizar("vsk-store://app/"), None);
        assert_eq!(analizar("vsk-store://app/aur/yay/de-mas"), None);
    }

    #[test]
    fn categoria_sin_id_o_con_de_mas_es_invalida() {
        assert_eq!(analizar("vsk-store://categoria"), None);
        assert_eq!(analizar("vsk-store://categoria/a/b"), None);
    }

    #[test]
    fn un_segmento_que_no_es_utf8_invalida_el_enlace_entero() {
        // `%FF` no es UTF-8. Tragarse el tramo roto convertía `app/aur/%FF` en
        // `app/aur` y ruteaba al detalle de un paquete que nadie pidió.
        assert_eq!(analizar("vsk-store://app/aur/%FF"), None);
        assert_eq!(analizar("vsk-store://app/%FF"), None);
        assert_eq!(analizar("vsk-store://categoria/%FF"), None);
        assert_eq!(analizar("vsk-store://instaladas/%FF"), None);
    }

    #[test]
    fn guardar_dos_veces_se_queda_con_la_ultima() {
        // Dos reaperturas seguidas antes de que el frontend pregunte: gana la
        // última, que es a donde quiso ir quien hizo clic al final.
        let pendiente = EnlacePendiente::default();
        pendiente.guardar(AccionNavegacion::Seccion {
            nombre: "descubrir".to_string(),
        });
        pendiente.guardar(AccionNavegacion::Seccion {
            nombre: "instaladas".to_string(),
        });
        assert_eq!(
            pendiente.tomar(),
            Some(AccionNavegacion::Seccion {
                nombre: "instaladas".to_string(),
            })
        );
    }

    #[test]
    fn la_accion_se_serializa_con_el_tag_que_espera_el_frontend() {
        let json = serde_json::to_value(AccionNavegacion::Detalle {
            origen: "aur".to_string(),
            nombre: "yay".to_string(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"tipo": "detalle", "origen": "aur", "nombre": "yay"})
        );
    }

    #[test]
    fn pendiente_guarda_y_drena() {
        let pendiente = EnlacePendiente::default();
        assert_eq!(pendiente.tomar(), None);

        pendiente.guardar(AccionNavegacion::Seccion {
            nombre: "descubrir".to_string(),
        });
        assert_eq!(
            pendiente.tomar(),
            Some(AccionNavegacion::Seccion {
                nombre: "descubrir".to_string(),
            })
        );
        // Drenada: la segunda vez ya no hay nada.
        assert_eq!(pendiente.tomar(), None);
    }
}
