//! La abstracción de fuente de paquetes y el motor que fusiona sus búsquedas.
//!
//! La tienda tiene tres fuentes —los repositorios de pacman, el AUR y los
//! AppImage— y antes se mezclaban a mano dentro de `comandos::buscar`: la fusión
//! conocía cada fuente por su nombre, en qué orden iba y contra qué se
//! deduplicaba. Agregar una cuarta era volver a tocar esa función.
//!
//! Acá cada fuente es un [`PackageBackend`] que declara, con [`MergePolicy`],
//! dónde caen sus resultados y si se deduplican; [`fusionar`] los recorre en
//! orden sin saber cuántos son ni cuáles. `comandos::buscar` arma la lista de
//! backends habilitados y delega: una fuente nueva se registra en esa lista y la
//! fusión no cambia.
//!
//! ## El lado de lectura y el de escritura
//!
//! El trait unifica la **lectura** —buscar, listar lo instalado, las
//! actualizaciones y la ficha—, que es lo que de verdad comparte una forma entre
//! las tres fuentes. La **escritura** no: pacman instala por el demonio, el AUR
//! compila en segundo plano y un AppImage se «instala» integrando un archivo que
//! la persona arrastró, no un nombre de paquete. Forzar un `install` uniforme
//! metería ramas muertas en los backends y cambiaría comandos que el frontend ya
//! llama con firmas distintas, así que instalar, quitar y actualizar siguen en
//! sus comandos (`comandos::instalar`, `quitar`, `actualizar_todo`,
//! `instalar_del_aur`, `integrar_appimage`, …) y no están en el trait.

use std::collections::HashSet;
use std::path::PathBuf;

use async_trait::async_trait;
use reqwest::Client;

use crate::appimage::AppImage;
use crate::aur;
use crate::lector::Lector;
use crate::tipos::{Detalle, Pagina, Tarjeta};

/// Cómo participa un backend en la fusión de resultados de búsqueda.
///
/// Es lo que antes estaba implícito en el orden de las líneas de `buscar`: los
/// AppImage al frente, pacman en el medio y el AUR al final, y sólo el AUR
/// descartando lo que ya había aparecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergePolicy {
    /// Posición en la lista fusionada: el `order` más chico va antes. Se dejan
    /// huecos para que una fuente nueva pueda meterse en el medio sin renumerar.
    pub order: i32,
    /// Si sus resultados se descartan cuando el nombre ya lo trajo un backend
    /// anterior. Los AppImage y pacman no se deduplican entre sí —un AppImage y
    /// un paquete que se llamen igual aparecen los dos—; el AUR sí, contra todo
    /// lo acumulado.
    pub dedup: bool,
}

/// Una fuente de paquetes de la tienda.
///
/// Los métodos de lectura devuelven los mismos tipos que la ventana ya conoce,
/// así que la fusión y los comandos no distinguen de qué fuente salió cada
/// tarjeta. Un backend que falla en `search` no rompe la búsqueda: aporta nada
/// (ver [`fusionar`]).
#[async_trait]
pub trait PackageBackend: Send + Sync {
    /// Un nombre corto, para registro y depuración.
    fn id(&self) -> &'static str;

    /// Dónde cae en la fusión y cómo se deduplica.
    fn merge_policy(&self) -> MergePolicy;

    /// Busca y devuelve una página con su total propio. Para pacman el total es
    /// el de coincidencias y puede superar lo que la página muestra; para el
    /// resto coincide con la cantidad de resultados.
    async fn search(&self, texto: &str, limite: usize) -> Result<Pagina, String>;

    /// Lo instalado de esta fuente que coincide con el texto.
    async fn list_installed(&self, texto: &str) -> Result<Pagina, String>;

    /// Lo que esta fuente puede actualizar.
    async fn list_updates(&self) -> Result<Vec<Tarjeta>, String>;

    /// La ficha de un paquete de esta fuente, o `None` si no lo tiene.
    async fn details(&self, nombre: &str) -> Result<Option<Detalle>, String>;
}

/// Fusiona las búsquedas de varios backends en una sola página.
///
/// Reproduce exactamente la mezcla que antes vivía a mano en `comandos::buscar`:
/// recorre los backends en el orden de su [`MergePolicy`], descarta de los que
/// deduplican lo que ya apareció, y suma los totales. El total y el truncado al
/// límite se calculan acá, no en los backends. El límite se aplica **al final**,
/// sobre la lista fusionada, nunca a cada fuente: pedir sesenta y recibir el
/// doble —sesenta de cada lado— es lo que había que evitar.
pub async fn fusionar(backends: &[Box<dyn PackageBackend>], texto: &str, limite: usize) -> Pagina {
    let mut ordenados: Vec<&dyn PackageBackend> = backends.iter().map(|b| &**b).collect();
    ordenados.sort_by_key(|b| b.merge_policy().order);

    let mut resultados: Vec<Tarjeta> = Vec::new();
    let mut total: usize = 0;
    // Los nombres ya presentes en la lista, para que un backend con dedup
    // descarte lo repetido. Se llena con todo lo que aporta cada backend —también
    // los que no deduplican—, porque el que sí deduplica lo hace contra todos.
    let mut vistos: HashSet<String> = HashSet::new();

    for backend in ordenados {
        // Un fallo no se lleva puesta la búsqueda: el backend aporta nada. Es lo
        // que la mezcla vieja hacía con un error del AUR —sin red, lo demás
        // seguía estando—.
        let Ok(pagina) = backend.search(texto, limite).await else {
            continue;
        };

        let bruto = pagina.resultados.len();
        let aportados: Vec<Tarjeta> = if backend.merge_policy().dedup {
            pagina
                .resultados
                .into_iter()
                .filter(|t| !vistos.contains(&t.nombre))
                .collect()
        } else {
            pagina.resultados
        };

        // El total que aporta es su total propio menos lo que el dedup sacó: así
        // pacman suma su cuenta de coincidencias entera y el AUR suma sólo lo que
        // quedó después de deduplicar.
        total += pagina.total - (bruto - aportados.len());
        for tarjeta in &aportados {
            vistos.insert(tarjeta.nombre.clone());
        }
        resultados.extend(aportados);
    }

    resultados.truncate(limite);
    Pagina { resultados, total }
}

/// Los repositorios de pacman, leídos por el [`Lector`] sin privilegios.
///
/// Instalar, quitar y actualizar **no** pasan por acá: los hace el demonio
/// (`comandos::instalar`, `quitar`, `actualizar_todo`). Este backend sólo lee.
pub struct PacmanBackend {
    lector: Lector,
    /// Para bajar las capturas de la ficha, que son URL remotas.
    http: Client,
    /// `~/.cache/vasak-store`, donde quedan las capturas bajadas.
    cache: PathBuf,
}

impl PacmanBackend {
    pub fn new(lector: Lector, http: Client, cache: PathBuf) -> PacmanBackend {
        PacmanBackend {
            lector,
            http,
            cache,
        }
    }
}

#[async_trait]
impl PackageBackend for PacmanBackend {
    fn id(&self) -> &'static str {
        "pacman"
    }

    fn merge_policy(&self) -> MergePolicy {
        // En el medio: después de los AppImage de la persona, antes del AUR.
        MergePolicy {
            order: 20,
            dedup: false,
        }
    }

    async fn search(&self, texto: &str, limite: usize) -> Result<Pagina, String> {
        Ok(self.lector.buscar(texto.to_string(), limite).await)
    }

    async fn list_installed(&self, texto: &str) -> Result<Pagina, String> {
        Ok(self.lector.instaladas(texto.to_string()).await)
    }

    async fn list_updates(&self) -> Result<Vec<Tarjeta>, String> {
        Ok(self.lector.actualizaciones().await)
    }

    async fn details(&self, nombre: &str) -> Result<Option<Detalle>, String> {
        let Some((mut detalle, capturas)) = self.lector.detalle(nombre.to_string()).await else {
            return Ok(None);
        };

        // Las capturas se bajan en paralelo: son tres o cuatro servidores
        // distintos y esperarlos de a uno multiplica la espera por cuatro. El
        // hilo de lectura no tiene red, así que las entrega como URL y se bajan
        // acá.
        let bajadas = futures_util::future::join_all(capturas.into_iter().map(|captura| {
            let cache = self.cache.clone();
            let http = self.http.clone();
            async move {
                crate::medios::traer_captura(&captura.url, &cache, &http)
                    .await
                    .map(|ruta| (ruta, captura.titulo))
            }
        }))
        .await;

        crate::lector::con_capturas(&mut detalle, bajadas.into_iter().flatten().collect());
        Ok(Some(detalle))
    }
}

/// El AUR: recetas que compila la persona. Sólo lectura acá; instalar es
/// compilar en segundo plano (`comandos::instalar_del_aur`).
pub struct AurBackend;

impl AurBackend {
    pub fn new() -> AurBackend {
        AurBackend
    }
}

impl Default for AurBackend {
    fn default() -> Self {
        AurBackend::new()
    }
}

#[async_trait]
impl PackageBackend for AurBackend {
    fn id(&self) -> &'static str {
        "aur"
    }

    fn merge_policy(&self) -> MergePolicy {
        // Al final y deduplicando: es la fuente de menos confianza, y un paquete
        // que alguien subió ayer no tiene que tapar al oficial del mismo nombre.
        MergePolicy {
            order: 30,
            dedup: true,
        }
    }

    async fn search(&self, texto: &str, _limite: usize) -> Result<Pagina, String> {
        // `aur::buscar` ya devuelve vacío para consultas de menos de dos
        // caracteres, y un error (sin red) lo propaga: la fusión lo ignora.
        let tarjetas = aur::buscar(texto).await?;
        let total = tarjetas.len();
        Ok(Pagina {
            resultados: tarjetas,
            total,
        })
    }

    async fn list_installed(&self, _texto: &str) -> Result<Pagina, String> {
        // El AUR no lleva registro de lo instalado: una vez compilado, un paquete
        // es un paquete del sistema y lo cuenta pacman.
        Ok(Pagina {
            resultados: Vec::new(),
            total: 0,
        })
    }

    async fn list_updates(&self) -> Result<Vec<Tarjeta>, String> {
        Ok(Vec::new())
    }

    async fn details(&self, nombre: &str) -> Result<Option<Detalle>, String> {
        aur::detalle(nombre).await
    }
}

/// Los AppImage de la persona: los que la tienda integró y los que ya estaban.
///
/// Trabaja sobre la lista que arma y cachea `comandos::Estado` —el mismo recorrido
/// que usa el comando `appimages`—, así que no vuelve a tocar el disco. «Instalar»
/// un AppImage es integrar un archivo, no un nombre, y no tiene actualización:
/// eso vive en `comandos::integrar_appimage` y `quitar_appimage`.
pub struct AppImageBackend {
    appimages: Vec<AppImage>,
}

impl AppImageBackend {
    pub fn new(appimages: Vec<AppImage>) -> AppImageBackend {
        AppImageBackend { appimages }
    }

    /// Los que coinciden con el texto, como tarjetas.
    fn coincidentes(&self, texto: &str) -> Vec<Tarjeta> {
        self.appimages
            .iter()
            .filter(|a| crate::lector::puntaje(texto, &a.id, &a.titulo).is_some())
            .map(|a| a.como_tarjeta())
            .collect()
    }
}

#[async_trait]
impl PackageBackend for AppImageBackend {
    fn id(&self) -> &'static str {
        "appimage"
    }

    fn merge_policy(&self) -> MergePolicy {
        // Al frente y sin deduplicar: son pocos y son de la persona, así que si
        // uno coincide es casi seguro el que buscaba.
        MergePolicy {
            order: 10,
            dedup: false,
        }
    }

    async fn search(&self, texto: &str, _limite: usize) -> Result<Pagina, String> {
        let resultados = self.coincidentes(texto);
        let total = resultados.len();
        Ok(Pagina { resultados, total })
    }

    async fn list_installed(&self, texto: &str) -> Result<Pagina, String> {
        // Un AppImage integrado es, a los ojos de la persona, algo instalado.
        let resultados = self.coincidentes(texto);
        let total = resultados.len();
        Ok(Pagina { resultados, total })
    }

    async fn list_updates(&self) -> Result<Vec<Tarjeta>, String> {
        // Un AppImage es un archivo suelto: la tienda no sabe si hay una versión
        // nueva ni de dónde la traería.
        Ok(Vec::new())
    }

    async fn details(&self, _nombre: &str) -> Result<Option<Detalle>, String> {
        // La ventana abre la ficha de un AppImage con sus propios comandos, no
        // con la del catálogo de paquetes.
        Ok(None)
    }
}

#[cfg(test)]
mod pruebas {
    //! Caracterización de [`fusionar`]: fijan la mezcla que antes vivía a mano
    //! en `comandos::buscar`. Usan backends de mentira con las mismas
    //! `MergePolicy` que las fuentes reales (appimage 10, pacman 20, aur 30).

    use super::*;
    use crate::tipos::{Icono, Origen};

    /// Un backend con la página que se le diga, o con un error.
    struct Falso {
        politica: MergePolicy,
        respuesta: Result<Pagina, String>,
    }

    #[async_trait]
    impl PackageBackend for Falso {
        fn id(&self) -> &'static str {
            "falso"
        }
        fn merge_policy(&self) -> MergePolicy {
            self.politica
        }
        async fn search(&self, _texto: &str, _limite: usize) -> Result<Pagina, String> {
            self.respuesta.clone()
        }
        async fn list_installed(&self, _texto: &str) -> Result<Pagina, String> {
            Err("no se usa".into())
        }
        async fn list_updates(&self) -> Result<Vec<Tarjeta>, String> {
            Err("no se usa".into())
        }
        async fn details(&self, _nombre: &str) -> Result<Option<Detalle>, String> {
            Err("no se usa".into())
        }
    }

    fn tarjeta(nombre: &str, repositorio: &str) -> Tarjeta {
        Tarjeta {
            nombre: nombre.to_string(),
            titulo: nombre.to_string(),
            resumen: String::new(),
            version: "1".to_string(),
            origen: Origen::Repositorio,
            repositorio: repositorio.to_string(),
            instalada: false,
            actualizable: None,
            tamano: 0,
            icono: Icono::default(),
            categorias: Vec::new(),
            votos: None,
            popularidad: None,
            actualizado: None,
            captura: None,
        }
    }

    /// Una página cuyo total coincide con lo que trae.
    fn pagina(nombres: &[&str], repo: &str) -> Pagina {
        pagina_con_total(nombres, repo, nombres.len())
    }

    fn pagina_con_total(nombres: &[&str], repo: &str, total: usize) -> Pagina {
        Pagina {
            resultados: nombres.iter().map(|n| tarjeta(n, repo)).collect(),
            total,
        }
    }

    fn backend(
        order: i32,
        dedup: bool,
        respuesta: Result<Pagina, String>,
    ) -> Box<dyn PackageBackend> {
        Box::new(Falso {
            politica: MergePolicy { order, dedup },
            respuesta,
        })
    }

    fn appimage(respuesta: Result<Pagina, String>) -> Box<dyn PackageBackend> {
        backend(10, false, respuesta)
    }
    fn pacman(respuesta: Result<Pagina, String>) -> Box<dyn PackageBackend> {
        backend(20, false, respuesta)
    }
    fn aur(respuesta: Result<Pagina, String>) -> Box<dyn PackageBackend> {
        backend(30, true, respuesta)
    }

    /// `nombre@repositorio` de cada resultado, para afirmar orden y origen.
    fn claves(p: &Pagina) -> Vec<String> {
        p.resultados
            .iter()
            .map(|t| format!("{}@{}", t.nombre, t.repositorio))
            .collect()
    }

    #[tokio::test]
    async fn los_backends_se_fusionan_por_orden_ascendente_sin_importar_como_llegan() {
        // Llegan al revés: aur, pacman, appimage.
        let backends = vec![
            aur(Ok(pagina(&["u1"], "aur"))),
            pacman(Ok(pagina(&["p1", "p2"], "extra"))),
            appimage(Ok(pagina(&["a1"], "appimage"))),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(
            claves(&p),
            ["a1@appimage", "p1@extra", "p2@extra", "u1@aur"]
        );
    }

    #[tokio::test]
    async fn un_nombre_repetido_entre_appimage_y_pacman_aparece_dos_veces() {
        let backends = vec![
            appimage(Ok(pagina(&["firefox"], "appimage"))),
            pacman(Ok(pagina(&["firefox"], "extra"))),
        ];
        let p = fusionar(&backends, "firefox", 60).await;
        assert_eq!(claves(&p), ["firefox@appimage", "firefox@extra"]);
        assert_eq!(p.total, 2);
    }

    #[tokio::test]
    async fn el_aur_descarta_lo_que_ya_trajo_pacman() {
        let backends = vec![
            pacman(Ok(pagina(&["paru", "yay"], "extra"))),
            aur(Ok(pagina(&["yay", "nuevo"], "aur"))),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(claves(&p), ["paru@extra", "yay@extra", "nuevo@aur"]);
    }

    #[tokio::test]
    async fn el_aur_descarta_lo_que_ya_trajo_un_appimage() {
        let backends = vec![
            appimage(Ok(pagina(&["obsidian"], "appimage"))),
            pacman(Ok(pagina(&["otro"], "extra"))),
            aur(Ok(pagina(&["obsidian", "nuevo"], "aur"))),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(claves(&p), ["obsidian@appimage", "otro@extra", "nuevo@aur"]);
    }

    #[tokio::test]
    async fn el_total_suma_el_de_pacman_entero_y_del_aur_lo_que_sobrevive() {
        // Pacman muestra 2 de 50 coincidencias; el aur trae 2 y una ya estaba.
        let backends = vec![
            appimage(Ok(pagina(&["a1"], "appimage"))),
            pacman(Ok(pagina_con_total(&["p1", "p2"], "extra", 50))),
            aur(Ok(pagina(&["p1", "u1"], "aur"))),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(p.resultados.len(), 4);
        assert_eq!(p.total, 1 + 50 + 1);
        assert_ne!(p.total, p.resultados.len());
    }

    #[tokio::test]
    async fn el_limite_trunca_al_final_pero_el_total_cuenta_todo() {
        let backends = vec![
            appimage(Ok(pagina(&["a1", "a2"], "appimage"))),
            pacman(Ok(pagina(&["p1", "p2"], "extra"))),
            aur(Ok(pagina(&["u1", "u2"], "aur"))),
        ];
        let p = fusionar(&backends, "x", 3).await;
        assert_eq!(p.resultados.len(), 3);
        // Se corta la lista fusionada, no cada fuente: sobreviven los primeros.
        assert_eq!(claves(&p), ["a1@appimage", "a2@appimage", "p1@extra"]);
        assert_eq!(p.total, 6);
    }

    #[tokio::test]
    async fn un_backend_que_falla_no_rompe_la_busqueda() {
        let backends = vec![
            appimage(Ok(pagina(&["a1"], "appimage"))),
            pacman(Ok(pagina(&["p1"], "extra"))),
            aur(Err("sin red".into())),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(claves(&p), ["a1@appimage", "p1@extra"]);
        assert_eq!(p.total, 2);
    }

    #[tokio::test]
    async fn un_backend_del_medio_que_falla_no_corta_a_los_demas() {
        let backends = vec![
            appimage(Ok(pagina(&["a1"], "appimage"))),
            pacman(Err("lector caído".into())),
            aur(Ok(pagina(&["u1"], "aur"))),
        ];
        let p = fusionar(&backends, "x", 60).await;
        assert_eq!(claves(&p), ["a1@appimage", "u1@aur"]);
        assert_eq!(p.total, 2);
    }

    #[tokio::test]
    async fn sin_backends_la_pagina_es_vacia() {
        let p = fusionar(&[], "x", 60).await;
        assert!(p.resultados.is_empty());
        assert_eq!(p.total, 0);
    }

    fn imagen(id: &str, titulo: &str) -> AppImage {
        AppImage {
            id: id.to_string(),
            titulo: titulo.to_string(),
            ruta: format!("/home/x/{id}.AppImage"),
            tamano: 2048,
            integrado: 1_700_000_000,
            en_el_menu: true,
            administrado: true,
        }
    }

    fn appimages() -> AppImageBackend {
        AppImageBackend::new(vec![
            imagen("obsidian", "Obsidian"),
            imagen("kdenlive-24", "Editor de video"),
        ])
    }

    #[tokio::test]
    async fn appimage_busca_por_id_y_por_titulo() {
        let b = appimages();
        let por_id = b.search("obsid", 60).await.unwrap();
        assert_eq!(claves(&por_id), ["obsidian@appimage"]);
        assert_eq!(por_id.total, 1);
        let por_titulo = b.search("video", 60).await.unwrap();
        assert_eq!(claves(&por_titulo), ["kdenlive-24@appimage"]);
    }

    #[tokio::test]
    async fn appimage_sin_coincidencias_devuelve_vacio_y_texto_vacio_trae_todos() {
        let b = appimages();
        let nada = b.search("zzzz", 60).await.unwrap();
        assert!(nada.resultados.is_empty());
        assert_eq!(nada.total, 0);
        let todos = b.search("", 60).await.unwrap();
        assert_eq!(todos.resultados.len(), 2);
        assert_eq!(todos.total, 2);
    }

    #[tokio::test]
    async fn appimage_instalados_filtran_igual_que_la_busqueda() {
        let b = appimages();
        let p = b.list_installed("obsid").await.unwrap();
        assert_eq!(claves(&p), ["obsidian@appimage"]);
        assert_eq!(p.total, 1);
        assert_eq!(b.list_installed("").await.unwrap().total, 2);
        assert_eq!(b.list_installed("zzzz").await.unwrap().total, 0);
    }

    #[tokio::test]
    async fn la_tarjeta_de_un_appimage_dice_que_esta_instalado() {
        let p = appimages().search("obsidian", 60).await.unwrap();
        let t = &p.resultados[0];
        assert_eq!(t.nombre, "obsidian");
        assert_eq!(t.titulo, "Obsidian");
        assert_eq!(t.repositorio, "appimage");
        assert!(matches!(t.origen, Origen::Appimage));
        assert!(t.instalada);
        assert_eq!(t.tamano, 2048);
    }

    #[tokio::test]
    async fn appimage_no_tiene_actualizaciones_ni_ficha_y_declara_su_politica() {
        let b = appimages();
        assert!(b.list_updates().await.unwrap().is_empty());
        assert!(b.details("obsidian").await.unwrap().is_none());
        assert_eq!(b.id(), "appimage");
        assert_eq!(
            b.merge_policy(),
            MergePolicy {
                order: 10,
                dedup: false
            }
        );
    }

    #[tokio::test]
    async fn aur_no_lleva_registro_de_instalados_ni_actualizaciones() {
        let b = AurBackend::new();
        let p = b.list_installed("yay").await.unwrap();
        assert!(p.resultados.is_empty());
        assert_eq!(p.total, 0);
        assert!(b.list_updates().await.unwrap().is_empty());
        assert_eq!(b.id(), "aur");
        assert_eq!(
            b.merge_policy(),
            MergePolicy {
                order: 30,
                dedup: true
            }
        );
    }

    #[test]
    fn pacman_declara_su_id_y_su_politica() {
        crate::tls::instalar();
        let b = PacmanBackend::new(
            Lector::sin_hilo(),
            Client::new(),
            std::path::PathBuf::from("/tmp"),
        );
        assert_eq!(b.id(), "pacman");
        assert_eq!(
            b.merge_policy(),
            MergePolicy {
                order: 20,
                dedup: false
            }
        );
    }

    #[tokio::test]
    async fn pacman_con_el_lector_caido_aporta_paginas_vacias() {
        crate::tls::instalar();
        let b = PacmanBackend::new(
            Lector::sin_hilo(),
            Client::new(),
            std::path::PathBuf::from("/tmp"),
        );
        let p = b.search("firefox", 60).await.unwrap();
        assert!(p.resultados.is_empty());
        assert_eq!(p.total, 0);
        assert_eq!(b.list_installed("x").await.unwrap().total, 0);
        assert!(b.list_updates().await.unwrap().is_empty());
        assert!(b.details("firefox").await.unwrap().is_none());
    }
}
