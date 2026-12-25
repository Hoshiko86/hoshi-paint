catalog_keys! {
    global: LayersText;
    ui {
        layer_add => set_layer_add,
        layer_copy => set_layer_copy,
        layer_delete => set_layer_delete,
        layer_duplicate => set_layer_duplicate,
        layer_merge => set_layer_merge,
        layer_move_down => set_layer_move_down,
        layer_move_up => set_layer_move_up,
        layer_name => set_layer_name,
        layer_numbered => set_layer_numbered,
        layer_opacity => set_layer_opacity,
        layer_properties => set_layer_properties,
        layer_visible => set_layer_visible,
    }
    rust {
        layer_background,
    }
}
