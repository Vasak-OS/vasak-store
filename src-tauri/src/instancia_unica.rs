//! Instancia única: al reabrir la tienda con la ventana ya abierta, en vez de
//! levantar un segundo backend de Rust y otro WebKit, se trae al frente la
//! ventana que ya está. Es el grueso del ahorro de Vasak-OS/.github#60: no se
//! abre ninguna webview nueva.
//!
//! Todo el pegamento de ventana y de D-Bus vive en este módulo aparte a
//! propósito: `app.yml` lo excluye de la cobertura (precedente
//! Vasak-OS/.github#61), porque son efectos de entorno —traer una ventana al
//! frente, hablarle al escritorio— que no se pueden medir en el runner. La
//! única pieza con lógica propia, `present_app_message`, queda factorizada y
//! testeable, con su prueba en `tests/instancia_unica.rs`.

use tauri::{AppHandle, Emitter, Manager};

/// Con qué nombre se le pide al escritorio traer la ventana al frente. Es el
/// `identifier` de `tauri.conf.json` sin el prefijo del dominio: el mismo
/// app-id con el que el escritorio une la entrada del menú con la ventana.
const APP_ID: &str = "vasak-store";

/// El evento con el que la segunda invocación le pasa a la primera a qué
/// pantalla navegar. El frontend lo escucha con `listen`.
const EVENTO_NAVEGAR: &str = "navegar-a";

/// Trae al frente la ventana `main` de la instancia que ya estaba corriendo.
///
/// Lo llama `reabrir`, que a su vez corre desde el callback de
/// `tauri-plugin-single-instance`, **dentro** del proceso vivo: la segunda
/// invocación sólo dispara esto y sale, sin un segundo backend. Enfocar es la
/// mitad del trabajo de reabrir; la otra —rutear el deep-link `vsk-store://…`
/// si lo hay— la hace `reabrir`.
pub fn traer_al_frente(app: &AppHandle) {
    // El foco directo sólo aplica si la ventana ya existe. Una segunda
    // invocación podría llegar mientras el primer proceso todavía está creando
    // `main` —la ventana se construye después de que este callback quede
    // registrado—: ahí no hay ventana que enfocar, pero el pedido al escritorio
    // se manda igual para no perder la activación en esa ventana de arranque.
    if let Some(ventana) = app.get_webview_window("main") {
        let _ = ventana.unminimize();
        let _ = ventana.show();
        let _ = ventana.set_focus();
    }
    // En Wayland `set_focus` no alcanza: un cliente no puede traerse solo al
    // frente, el protocolo no lo permite. Hay que pedírselo al escritorio por
    // D-Bus, igual que vasak-settings y vasak-text. Va siempre, exista o no la
    // ventana todavía.
    tauri::async_runtime::spawn(pedir_al_frente());
}

/// Lo que corre al reabrir la tienda: traerla al frente y, si la reapertura
/// trae un deep-link `vsk-store://…`, rutear a esa pantalla.
///
/// Lo llama el callback de `tauri-plugin-single-instance`, **dentro** del
/// proceso vivo (ver el encabezado del módulo): la segunda invocación sólo
/// dispara esto y sale, sin un segundo backend. El parseo del enlace vive en el
/// crate `vasak_store_deeplink`, que es lógica pura y sí se mide; acá queda sólo
/// el pegamento de entorno —enfocar, emitir el evento— que `app.yml` excluye.
pub fn reabrir(app: &AppHandle, argv: Vec<String>) {
    traer_al_frente(app);

    // El primer argumento es el ejecutable; los deep-links vienen después, igual
    // que en `vasak-text`.
    if let Some(accion) = vasak_store_deeplink::de_argumentos(argv.into_iter().skip(1)) {
        // Se guarda **y** se emite, por la misma carrera que en `vasak-text`: un
        // evento emitido antes de que el frontend registre su `listen` no llega
        // a nadie, y eso pasa si la ventana todavía está arrancando. Guardado, lo
        // recoge el comando `enlace_de_apertura`. Ver
        // `vasak_store_deeplink::EnlacePendiente`.
        app.state::<vasak_store_deeplink::EnlacePendiente>()
            .guardar(accion.clone());
        if let Some(ventana) = app.get_webview_window("main") {
            let _ = ventana.emit(EVENTO_NAVEGAR, accion);
        }
    }
}

/// Le pide al escritorio que ponga esta ventana adelante.
///
/// Sin esto, en Wayland reabrir la tienda con la ventana detrás de la terminal
/// que la llamó no la traía adelante y parecía que no había pasado nada.
async fn pedir_al_frente() {
    let conexion = match zbus::Connection::session().await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[tienda] sin bus de sesión para pedir el frente: {e}");
            return;
        }
    };

    match present_app_message() {
        Ok(mensaje) => {
            if let Err(e) = conexion.send(&mensaje).await {
                eprintln!("[tienda] no se pudo pedir traer la ventana al frente: {e}");
            }
        }
        Err(e) => eprintln!("[tienda] no se pudo armar el pedido de traer al frente: {e}"),
    }
}

/// El pedido `PresentApp` al escritorio, armado pero sin mandarlo: separado
/// para poder probar que lleva el app-id correcto, que no espera respuesta y
/// que no arranca el escritorio si no está.
pub fn present_app_message() -> zbus::Result<zbus::message::Message> {
    zbus::message::Message::method_call("/org/vasak/os/Desktop", "PresentApp")
        .and_then(|b| b.destination("org.vasak.os.Desktop"))
        .and_then(|b| b.interface("org.vasak.os.Desktop"))
        .and_then(|b| b.with_flags(zbus::message::Flags::NoReplyExpected))
        // Y sin arrancar el escritorio si no está: reabrir la tienda no tiene
        // por qué encenderlo. `NoReplyExpected` no evita esa activación, hace
        // falta decirlo aparte.
        .and_then(|b| b.with_flags(zbus::message::Flags::NoAutoStart))
        .and_then(|b| b.build(&(APP_ID,)))
}
