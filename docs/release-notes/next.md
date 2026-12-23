# Pendiente para la próxima versión · Pending for the next release

## Español

### Novedades

- **Iconos propios.** Los paneles, los menús y las ventanas usan dibujos hechos por Nodalia: piezas sólidas y redondeadas, siempre con la misma separación entre ellas, y cada pieza tiene el color de lo que representa.
- **Un mismo lenguaje.** Todas las apps de ingeniería dibujan sus iconos con el mismo juego, así que una misma orden se ve igual en todas.
- **Nítidos en claro y en oscuro.** Los bordes se ajustan a los píxeles de la pantalla, y una orden desactivada se ve en un solo tono.
- **Las herramientas de dibujo no cambian.** Siguen con sus iconos detallados, en los que el color dice qué hace cada parte.
- **Icono de la aplicación nuevo.** Gustave Eiffel sigue siendo la cara de Forja, ahora dibujado por Nodalia, entre las celosías de su torre. Las apps de ingeniería comparten el fondo de grafito y una forma luminosa en su color, para reconocerlas juntas de un vistazo.
- **Asistente.** El botón de la barra de título abre un chat que trabaja en el dibujo que tienes delante: prepara unidades, escala y capas, dibuja, acota, monta la lámina con su cajetín, mira el resultado y lo comprueba. Cada paso se deshace con Deshacer. Eliges proveedor y modelo en Opciones ▸ Asistente y usas tu propia clave, que se guarda en el llavero del sistema.
- **Tus agentes en la ventana abierta.** Con el permiso de Opciones ▸ Asistente, Claude u otro agente con MCP trabaja en el Forja que tienes abierto y ves cada cambio. Está apagado hasta que lo actives, solo escucha en tu equipo, y no puede abrir, guardar ni imprimir archivos.
- **Más herramientas en `forja-cli mcp`.** `draw`, `set_up_drawing`, `make_sheet`, `view_drawing` y `review_drawing` hacen en pocas llamadas lo que antes pedía cientos.
- **Comprobar dibujo.** Señala objetos duplicados, contornos sin cerrar, textos encimados o ilegibles, cotas cuyo texto no es la medida y trabajo olvidado en la capa 0.
- **Muros, puertas y ventanas.** Un muro puede cerrarse en anillo con sus esquinas a inglete; las puertas dibujan su hoja y su giro, y las ventanas su vidrio.
- **Bloques dinámicos hechos en Forja.** El editor de bloques añade parámetros, acciones, estados de visibilidad y tablas de consulta desde su pestaña, la paleta o la línea de comandos, y las referencias giran, voltean, escalan y repiten como el bloque manda.
- **Preparar lámina.** `MVSETUP` coloca ventanas, las escala, alinea y gira sus vistas, y pone el cajetín.
- **Capas nuevas sin conciliar.** Llevan una marca en la paleta y en el administrador de capas.
- **Banner de carga.** Puedes fijar cuánto se queda como mínimo, y si Forja no llega a abrirse dos veces seguidas ofrece hacerlo con los ajustes de fábrica.
- **Bloques dinámicos.** El editor de bloques crea parámetros, acciones, pinzamientos, estados de visibilidad y tablas de consulta (BPARAMETER, BACTION, BVSTATE, BLOOKUPTABLE y las demás), y las referencias responden al girar, reflejar, escalar y repetir.
- **MVSETUP.** Crea ventanas en filas y columnas, les da escala, las alinea y coloca un cajetín.
- **Capas nuevas marcadas.** Las capas sin revisar llevan una marca en la paleta y en el administrador; un clic las acepta.

### Notas

- El asistente necesita una clave de un proveedor de IA, o un modelo en tu equipo. Pagas al proveedor lo que uses; Nodalia no cobra nada.
- La versión web no lleva asistente.

## English

### What's new

- **Our own icons.** The panels, the menus and the dialogs use drawings made by Nodalia: solid, rounded pieces with the same gap between them, and each piece has the colour of what it stands for.
- **One language.** All the Engineering apps draw their icons from the same set, so the same command looks the same in every one.
- **Sharp in light and dark.** Edges are fitted to the pixels of the screen, and a disabled command is drawn in a single tone.
- **The drawing tools stay as they are.** They keep their detailed icons, where colour says what each part does.
- **A new app icon.** Gustave Eiffel is still the face of Forja, now drawn by Nodalia, between the lattices of his tower. The Engineering apps share the graphite ground and one luminous shape in their colour, so they are recognised together at a glance.
- **Assistant.** The button in the title bar opens a chat that works on the drawing in front of you: it sets units, scale and layers, draws, dimensions, lays out the sheet with its title block, looks at the result and checks it. Undo takes back each step. Pick a provider and model in Options ▸ Assistant and use your own key, kept in the system keychain.
- **Your agents in the open window.** Once allowed in Options ▸ Assistant, Claude or another MCP agent works in the Forja you have open and you see every change. It is off until you turn it on, listens only on your computer, and cannot open, save or print files.
- **More tools in `forja-cli mcp`.** `draw`, `set_up_drawing`, `make_sheet`, `view_drawing` and `review_drawing` do in a few calls what used to take hundreds.
- **Check Drawing.** It points out duplicated objects, open outlines, overlapping or unreadable texts, dimensions whose text is not the measurement, and work left on layer 0.
- **Walls, doors and windows.** A wall can close into a ring with mitred corners; doors draw their leaf and swing, and windows their glass.
- **Dynamic blocks made in Forja.** The Block Editor adds parameters, actions, visibility states and lookup tables from its tab, the palette or the command line, and references rotate, flip, scale and repeat as the block says.
- **Set Up Sheet.** `MVSETUP` places viewports, scales them, aligns and turns their views, and adds the title block.
- **New layers not reconciled yet** carry a mark in the palette and the layer manager.
- **Loading banner.** You can set how long it stays at least, and if Forja fails to open twice in a row it offers to start with the default settings.
- **Dynamic blocks.** The Block Editor creates parameters, actions, grips, visibility states and lookup tables (BPARAMETER, BACTION, BVSTATE, BLOOKUPTABLE and the rest), and references now rotate, flip, scale and array.
- **MVSETUP.** Creates viewports in rows and columns, scales them, lines them up and places a title block.
- **New layers marked.** Layers not yet reviewed carry a mark in the palette and the manager; a click accepts them.

### Notes

- The assistant needs a key from an AI provider, or a model on your computer. You pay the provider for what you use; Nodalia charges nothing.
- The web version has no assistant.
