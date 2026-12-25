//! Locale selection and catalog fallback for the desktop adapter.

mod locales;
mod pseudo;

use self::locales::{FALLBACK, LOCALES, SupportedLocale, supported_locale};
use self::pseudo::PseudoLocale;
use crate::layout::Panel;
use crate::shortcuts::{self, Command, KeyNames, LayerCommand, Zoom};
use crate::{AppWindow, ColorPickerWindow, HistoryWindow, LayersWindow, Translations};
use hoshi_controller::ToolId;
use icu_decimal::{DecimalFormatter, DecimalFormatterPreferences, input::Decimal};
use icu_plurals::{PluralCategory, PluralRules, PluralRulesPreferences};
use slint::ComponentHandle;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

// The UI keys declare both the catalog name and the Slint setter; Rust-only
// keys are used directly by Localizer. Menu getters let tests read back the
// loaded titles. Keep each section alphabetized.
macro_rules! catalog_keys {
    (ui { $($key:ident => $setter:ident $(/ $getter:ident)?,)* } rust { $($rust:ident,)* }) => {
        #[cfg(test)]
        const UI_CATALOG_KEYS: &[&str] = &[$(stringify!($key),)*];
        #[cfg(test)]
        const RUST_CATALOG_KEYS: &[&str] = &[$(stringify!($rust),)*];
        #[cfg(test)]
        pub(crate) const REQUIRED_KEYS: &[&str] =
            &merge_catalog_keys::<{ UI_CATALOG_KEYS.len() + RUST_CATALOG_KEYS.len() }>();

        #[cfg(test)]
        fn loaded_menu_titles(translations: &Translations<'_>) -> BTreeMap<&'static str, slint::SharedString> {
            BTreeMap::from([$($((stringify!($key), translations.$getter()),)?)*])
        }

        fn apply_catalog(
            translations: &Translations<'_>,
            text: impl Fn(&str) -> slint::SharedString,
        ) {
            $(translations.$setter(text(stringify!($key)));)*
        }
    };
}

catalog_keys! {
    ui {
        activate_document => set_activate_document,
        add_to_palette => set_add_to_palette,
        add_to_palette_tooltip => set_add_to_palette_tooltip,
        alpha => set_alpha,
        anchor => set_anchor,
        anchor_bottom => set_anchor_bottom,
        anchor_bottom_left => set_anchor_bottom_left,
        anchor_bottom_right => set_anchor_bottom_right,
        anchor_center => set_anchor_center,
        anchor_left => set_anchor_left,
        anchor_right => set_anchor_right,
        anchor_top => set_anchor_top,
        anchor_top_left => set_anchor_top_left,
        anchor_top_right => set_anchor_top_right,
        antialiasing => set_antialiasing,
        apply_image_settings => set_apply_image_settings,
        background => set_background,
        background_black => set_background_black,
        background_primary => set_background_primary,
        background_secondary => set_background_secondary,
        background_transparent => set_background_transparent,
        background_white => set_background_white,
        bounds_heading => set_bounds_heading,
        bounds_height => set_bounds_height,
        bounds_height_label => set_bounds_height_label,
        bounds_tooltip => set_bounds_tooltip,
        bounds_width => set_bounds_width,
        bounds_width_label => set_bounds_width_label,
        bounds_x => set_bounds_x,
        bounds_y => set_bounds_y,
        brush => set_brush,
        brush_fill => set_brush_fill,
        brush_hardness => set_brush_hardness,
        brush_spacing => set_brush_spacing,
        brush_width => set_brush_width,
        cancel => set_cancel,
        cancel_closing_document => set_cancel_closing_document,
        cancel_shape => set_cancel_shape,
        canvas_anchor => set_canvas_anchor,
        canvas_label => set_canvas_label,
        cap_arrow => set_cap_arrow,
        cap_filled_arrow => set_cap_filled_arrow,
        cap_flat => set_cap_flat,
        cap_rounded => set_cap_rounded,
        choose_palette_slot => set_choose_palette_slot,
        clear_color_search => set_clear_color_search,
        clear_recent => set_clear_recent,
        clipboard_no_selection => set_clipboard_no_selection,
        clone_stamp => set_clone_stamp,
        close_document => set_close_document,
        close_panel => set_close_panel,
        color_name => set_color_name,
        color_name_placeholder => set_color_name_placeholder,
        color_name_tooltip => set_color_name_tooltip,
        color_palette => set_color_palette,
        colors => set_colors,
        colors_less => set_colors_less,
        colors_more => set_colors_more,
        colors_tooltip => set_colors_tooltip,
        commit_shape => set_commit_shape,
        confirm_format_and_save => set_confirm_format_and_save,
        corner_size => set_corner_size,
        corner_size_tooltip => set_corner_size_tooltip,
        create => set_create,
        crop_to_selection => set_crop_to_selection,
        current => set_current,
        current_color => set_current_color,
        current_state => set_current_state,
        curve_bezier => set_curve_bezier,
        curve_spline => set_curve_spline,
        curve_straight => set_curve_straight,
        curve_type => set_curve_type,
        dialog_canvas_size => set_dialog_canvas_size,
        dialog_new => set_dialog_new,
        dialog_resize => set_dialog_resize,
        discard_and_close => set_discard_and_close,
        dont_save => set_dont_save,
        draw_mode => set_draw_mode,
        editing_primary => set_editing_primary,
        editing_secondary => set_editing_secondary,
        ellipse => set_ellipse,
        ellipse_select => set_ellipse_select,
        end_cap => set_end_cap,
        eraser => set_eraser,
        error_clipboard_no_image => set_error_clipboard_no_image,
        error_clipboard_read => set_error_clipboard_read,
        error_clipboard_write => set_error_clipboard_write,
        error_history_corrupt => set_error_history_corrupt,
        error_history_io => set_error_history_io,
        error_memory_limit => set_error_memory_limit,
        export_palette => set_export_palette,
        export_palette_tooltip => set_export_palette_tooltip,
        eyedropper => set_eyedropper,
        file_operation_failed => set_file_operation_failed,
        fill => set_fill,
        fill_and_outline => set_fill_and_outline,
        fill_new_area => set_fill_new_area,
        fill_pattern => set_fill_pattern,
        finish_pixels => set_finish_pixels,
        finish_shape => set_finish_shape,
        fit_canvas => set_fit_canvas,
        flood_contiguous => set_flood_contiguous,
        flood_global => set_flood_global,
        flood_mode => set_flood_mode,
        flood_tolerance => set_flood_tolerance,
        gamma_correction => set_gamma_correction,
        gamma_tooltip => set_gamma_tooltip,
        handle_line_move => set_handle_line_move,
        handle_move_pivot => set_handle_move_pivot,
        handle_nub => set_handle_nub,
        handle_resize => set_handle_resize,
        handle_rotate => set_handle_rotate,
        height => set_height,
        hex_apply => set_hex_apply,
        hex_color => set_hex_color,
        hint_clone_stamp => set_hint_clone_stamp,
        hint_pencil => set_hint_pencil,
        history => set_history,
        history_merge_layer_down => set_history_merge_layer_down,
        hsv_range => set_hsv_range,
        hue => set_hue,
        hue_saturation_wheel => set_hue_saturation_wheel,
        image_background => set_image_background,
        image_edit_note => set_image_edit_note,
        image_height => set_image_height,
        image_units => set_image_units,
        image_width => set_image_width,
        import_palette => set_import_palette,
        import_palette_tooltip => set_import_palette_tooltip,
        jpeg_quality => set_jpeg_quality,
        lasso_select => set_lasso_select,
        layer => set_layer,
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
        layers => set_layers,
        line_curve => set_line_curve,
        line_dash => set_line_dash,
        line_dash_dot => set_line_dash_dot,
        line_dash_dot_dot => set_line_dash_dot_dot,
        line_dot => set_line_dot,
        line_solid => set_line_solid,
        line_style => set_line_style,
        lock_ratio => set_lock_ratio,
        lock_ratio_label => set_lock_ratio_label,
        lock_ratio_tooltip => set_lock_ratio_tooltip,
        magic_wand => set_magic_wand,
        maintain_aspect => set_maintain_aspect,
        menu_about => set_menu_about / get_menu_about,
        menu_actual_size => set_menu_actual_size / get_menu_actual_size,
        menu_canvas_size => set_menu_canvas_size / get_menu_canvas_size,
        menu_clear_recent => set_menu_clear_recent / get_menu_clear_recent,
        menu_close => set_menu_close / get_menu_close,
        menu_close_all => set_menu_close_all / get_menu_close_all,
        menu_copy => set_menu_copy / get_menu_copy,
        menu_copy_flattened => set_menu_copy_flattened / get_menu_copy_flattened,
        menu_copy_selection => set_menu_copy_selection / get_menu_copy_selection,
        menu_crop_to_selection => set_menu_crop_to_selection / get_menu_crop_to_selection,
        menu_cut => set_menu_cut / get_menu_cut,
        menu_deselect => set_menu_deselect / get_menu_deselect,
        menu_edit => set_menu_edit / get_menu_edit,
        menu_erase_selection => set_menu_erase_selection / get_menu_erase_selection,
        menu_exit => set_menu_exit / get_menu_exit,
        menu_file => set_menu_file / get_menu_file,
        menu_fill_selection => set_menu_fill_selection / get_menu_fill_selection,
        menu_flatten => set_menu_flatten / get_menu_flatten,
        menu_flip_horizontal => set_menu_flip_horizontal / get_menu_flip_horizontal,
        menu_flip_vertical => set_menu_flip_vertical / get_menu_flip_vertical,
        menu_help => set_menu_help / get_menu_help,
        menu_image => set_menu_image / get_menu_image,
        menu_invert_selection => set_menu_invert_selection / get_menu_invert_selection,
        menu_layer_above => set_menu_layer_above / get_menu_layer_above,
        menu_layer_add => set_menu_layer_add / get_menu_layer_add,
        menu_layer_below => set_menu_layer_below / get_menu_layer_below,
        menu_layer_bottom => set_menu_layer_bottom / get_menu_layer_bottom,
        menu_layer_delete => set_menu_layer_delete / get_menu_layer_delete,
        menu_layer_duplicate => set_menu_layer_duplicate / get_menu_layer_duplicate,
        menu_layer_flip_horizontal => set_menu_layer_flip_horizontal / get_menu_layer_flip_horizontal,
        menu_layer_flip_vertical => set_menu_layer_flip_vertical / get_menu_layer_flip_vertical,
        menu_layer_import => set_menu_layer_import / get_menu_layer_import,
        menu_layer_merge => set_menu_layer_merge / get_menu_layer_merge,
        menu_layer_move_bottom => set_menu_layer_move_bottom / get_menu_layer_move_bottom,
        menu_layer_move_down => set_menu_layer_move_down / get_menu_layer_move_down,
        menu_layer_move_top => set_menu_layer_move_top / get_menu_layer_move_top,
        menu_layer_move_up => set_menu_layer_move_up / get_menu_layer_move_up,
        menu_layer_properties => set_menu_layer_properties / get_menu_layer_properties,
        menu_layer_rotate_180 => set_menu_layer_rotate_180 / get_menu_layer_rotate_180,
        menu_layer_top => set_menu_layer_top / get_menu_layer_top,
        menu_layer_visibility => set_menu_layer_visibility / get_menu_layer_visibility,
        menu_layers => set_menu_layers / get_menu_layers,
        menu_new => set_menu_new / get_menu_new,
        menu_open => set_menu_open / get_menu_open,
        menu_open_recent => set_menu_open_recent / get_menu_open_recent,
        menu_paste => set_menu_paste / get_menu_paste,
        menu_paste_into_new_image => set_menu_paste_into_new_image / get_menu_paste_into_new_image,
        menu_paste_into_new_layer => set_menu_paste_into_new_layer / get_menu_paste_into_new_layer,
        menu_paste_selection => set_menu_paste_selection / get_menu_paste_selection,
        menu_paste_selection_add => set_menu_paste_selection_add / get_menu_paste_selection_add,
        menu_paste_selection_exclude => set_menu_paste_selection_exclude / get_menu_paste_selection_exclude,
        menu_paste_selection_intersect => set_menu_paste_selection_intersect / get_menu_paste_selection_intersect,
        menu_paste_selection_invert => set_menu_paste_selection_invert / get_menu_paste_selection_invert,
        menu_paste_selection_replace => set_menu_paste_selection_replace / get_menu_paste_selection_replace,
        menu_pixel_grid => set_menu_pixel_grid / get_menu_pixel_grid,
        menu_redo => set_menu_redo / get_menu_redo,
        menu_reset_layout => set_menu_reset_layout / get_menu_reset_layout,
        menu_resize => set_menu_resize / get_menu_resize,
        menu_rotate_180 => set_menu_rotate_180 / get_menu_rotate_180,
        menu_rotate_clockwise => set_menu_rotate_clockwise / get_menu_rotate_clockwise,
        menu_rotate_counter_clockwise => set_menu_rotate_counter_clockwise / get_menu_rotate_counter_clockwise,
        menu_save => set_menu_save / get_menu_save,
        menu_save_all => set_menu_save_all / get_menu_save_all,
        menu_save_as => set_menu_save_as / get_menu_save_as,
        menu_select_all => set_menu_select_all / get_menu_select_all,
        menu_undo => set_menu_undo / get_menu_undo,
        menu_view => set_menu_view / get_menu_view,
        menu_zoom_in => set_menu_zoom_in / get_menu_zoom_in,
        menu_zoom_out => set_menu_zoom_out / get_menu_zoom_out,
        menu_zoom_selection => set_menu_zoom_selection / get_menu_zoom_selection,
        menu_zoom_window => set_menu_zoom_window / get_menu_zoom_window,
        more_options => set_more_options,
        move_pixels => set_move_pixels,
        new_image_note => set_new_image_note,
        no_matching_colors => set_no_matching_colors,
        ok => set_ok,
        open_palettes_folder => set_open_palettes_folder,
        open_palettes_folder_tooltip => set_open_palettes_folder_tooltip,
        original => set_original,
        original_color => set_original_color,
        outline => set_outline,
        outline_width => set_outline_width,
        outline_width_label => set_outline_width_label,
        paint_bucket => set_paint_bucket,
        palette_size_tooltip => set_palette_size_tooltip,
        paste_canvas_expand => set_paste_canvas_expand,
        paste_canvas_keep => set_paste_canvas_keep,
        paste_canvas_message => set_paste_canvas_message,
        paste_canvas_title => set_paste_canvas_title,
        path_smoothing => set_path_smoothing,
        pattern_backward_diagonal => set_pattern_backward_diagonal,
        pattern_checkerboard => set_pattern_checkerboard,
        pattern_cross => set_pattern_cross,
        pattern_diagonal_cross => set_pattern_diagonal_cross,
        pattern_forward_diagonal => set_pattern_forward_diagonal,
        pattern_horizontal => set_pattern_horizontal,
        pattern_solid => set_pattern_solid,
        pattern_vertical => set_pattern_vertical,
        pencil => set_pencil,
        pick_from_screen => set_pick_from_screen,
        picker_after_click => set_picker_after_click,
        picker_after_pencil => set_picker_after_pencil,
        picker_after_previous => set_picker_after_previous,
        picker_after_stay => set_picker_after_stay,
        picker_editing_shape => set_picker_editing_shape,
        picker_next_color => set_picker_next_color,
        picker_sample_size => set_picker_sample_size,
        picker_sampling => set_picker_sampling,
        picker_sampling_image => set_picker_sampling_image,
        picker_sampling_layer => set_picker_sampling_layer,
        picker_sampling_screen => set_picker_sampling_screen,
        picker_size_11 => set_picker_size_11,
        picker_size_3 => set_picker_size_3,
        picker_size_31 => set_picker_size_31,
        picker_size_5 => set_picker_size_5,
        picker_size_51 => set_picker_size_51,
        picker_size_single => set_picker_size_single,
        pixel_resampling => set_pixel_resampling,
        pixels_per_inch => set_pixels_per_inch,
        primary_color => set_primary_color,
        rectangle => set_rectangle,
        rectangle_select => set_rectangle_select,
        redo => set_redo,
        redo_available => set_redo_available,
        resample_adaptive => set_resample_adaptive,
        resample_bicubic => set_resample_bicubic,
        resample_bicubic_smooth => set_resample_bicubic_smooth,
        resample_bilinear => set_resample_bilinear,
        resample_bilinear_low => set_resample_bilinear_low,
        resample_fant => set_resample_fant,
        resample_lanczos => set_resample_lanczos,
        resample_nearest => set_resample_nearest,
        resampling => set_resampling,
        resampling_label => set_resampling_label,
        reset_colors => set_reset_colors,
        reset_colors_label => set_reset_colors_label,
        reset_palette => set_reset_palette,
        reset_palette_tooltip => set_reset_palette_tooltip,
        reset_resampling => set_reset_resampling,
        reset_view => set_reset_view,
        resize_mode => set_resize_mode,
        resize_percentage => set_resize_percentage,
        resolution => set_resolution,
        resolution_label => set_resolution_label,
        restore => set_restore,
        restore_original_color => set_restore_original_color,
        rgb_range => set_rgb_range,
        rounded_rectangle => set_rounded_rectangle,
        rounded_rectangle_tooltip => set_rounded_rectangle_tooltip,
        save => set_save,
        save_before_closing => set_save_before_closing,
        save_changes_prefix => set_save_changes_prefix,
        save_changes_suffix => set_save_changes_suffix,
        save_changes_title => set_save_changes_title,
        save_configuration => set_save_configuration,
        save_format_guidance => set_save_format_guidance,
        save_palette_as => set_save_palette_as,
        save_palette_as_tooltip => set_save_palette_as_tooltip,
        screen_picker => set_screen_picker,
        secondary_color => set_secondary_color,
        select_height => set_select_height,
        select_mode => set_select_mode,
        select_mode_normal => set_select_mode_normal,
        select_mode_ratio => set_select_mode_ratio,
        select_mode_size => set_select_mode_size,
        select_width => set_select_width,
        shape_kind => set_shape_kind,
        shape_kind_tooltip => set_shape_kind_tooltip,
        shapes => set_shapes,
        show_all_96 => set_show_all_96,
        show_first_32 => set_show_first_32,
        size_absolute => set_size_absolute,
        size_percentage => set_size_percentage,
        start_cap => set_start_cap,
        swap_colors => set_swap_colors,
        swap_colors_label => set_swap_colors_label,
        tool => set_tool,
        tools => set_tools,
        undo => set_undo,
        unit_name_centimeters => set_unit_name_centimeters,
        unit_name_inches => set_unit_name_inches,
        unit_name_pixels => set_unit_name_pixels,
        unit_pixels => set_unit_pixels,
        units => set_units,
        unsaved_changes_warning => set_unsaved_changes_warning,
        use_color => set_use_color,
        width => set_width,
        zoom_in => set_zoom_in,
        zoom_out => set_zoom_out,
    }
    rust {
        all_files,
        bmp_image,
        bounds_error_position,
        bounds_error_size,
        cli_usage,
        color_error_hex,
        error_action_unavailable,
        error_bmp_dimensions,
        error_commit_shape_before_save,
        error_document_limit,
        error_document_missing,
        error_file_16bit,
        error_file_channel_depth,
        error_file_dimensions,
        error_file_icc,
        error_file_image,
        error_file_invalid_image,
        error_file_invalid_project,
        error_file_io,
        error_file_missing_name,
        error_file_missing_parent,
        error_file_not_regular,
        error_file_pdn_open,
        error_file_pdn_save,
        error_file_png,
        error_file_png_color,
        error_file_png_depth,
        error_file_png_empty,
        error_file_png_rows,
        error_file_png_truncated,
        error_file_read_only,
        error_file_save_format,
        error_flatten_required,
        error_jpeg_density,
        error_jpeg_dimensions,
        error_jpeg_transparency,
        error_no_document_to_save,
        error_open_limit,
        error_paste_too_large,
        error_path_open_in_tab,
        error_project_checksum,
        error_project_invalid_data,
        error_project_invalid_document,
        error_project_version,
        error_tga_dimensions,
        error_tiff_dimensions,
        error_webp_dimensions,
        history_add_layer,
        history_black_and_white,
        history_brightness_contrast,
        history_brush,
        history_canvas_size,
        history_clone_stamp,
        history_crop_to_selection,
        history_cut,
        history_delete_layer,
        history_deselect_all,
        history_duplicate_layer,
        history_ellipse,
        history_ellipse_select,
        history_erase_selection,
        history_eraser,
        history_fill_selection,
        history_finish_pixels,
        history_flatten,
        history_flatten_for_save,
        history_flip_horizontal,
        history_flip_layer_horizontal,
        history_flip_layer_vertical,
        history_flip_vertical,
        history_import_from_file,
        history_invert_alpha,
        history_invert_colors,
        history_invert_selection,
        history_lasso_select,
        history_layer_properties,
        history_line_curve,
        history_magic_wand,
        history_move_pixels,
        history_oldest,
        history_paint_bucket,
        history_paste,
        history_paste_into_new_layer,
        history_paste_selection,
        history_pencil,
        history_rectangle,
        history_rectangle_select,
        history_rename_layer,
        history_reorder_layer,
        history_resize,
        history_resolution,
        history_rotate_180,
        history_rotate_clockwise,
        history_rotate_counter_clockwise,
        history_rotate_layer_180,
        history_rounded_rectangle,
        history_select_all,
        history_status,
        history_status_cleanup,
        history_status_commit_first,
        history_status_no_image,
        history_status_no_memory,
        history_status_select_step,
        hoshi_layered_project,
        image_error_apply_limits,
        image_error_invalid_choice,
        image_error_not_positive,
        image_error_pixel_range,
        image_error_resolution_range,
        image_error_whole_pixels,
        image_summary,
        images_hoshi_projects,
        jpeg_image,
        jpeg_lossy_warning,
        key_alt,
        key_backspace,
        key_ctrl,
        key_delete,
        key_enter,
        key_escape,
        key_page_down,
        key_page_up,
        key_shift,
        key_tab,
        layer_background,
        open_image,
        palette_default,
        palette_dialog_file_name,
        palette_dialog_filter,
        palette_dialog_import,
        palette_error_color,
        palette_error_folder,
        palette_error_io,
        palette_error_is_folder,
        palette_error_list,
        palette_error_no_storage,
        palette_error_not_utf8,
        palette_error_open_folder,
        palette_error_read,
        palette_error_read_only,
        palette_error_rollback,
        palette_error_selection,
        palette_error_settings_destination,
        palette_error_settings_invalid,
        palette_error_settings_read,
        palette_error_settings_version,
        palette_error_settings_write,
        palette_error_slot,
        palette_error_temporary,
        palette_error_too_large,
        palette_error_unicode_path,
        palette_error_unknown_color_name,
        palette_error_write,
        png_image,
        save_as,
        save_failed_preserved,
        save_flatten_warning,
        save_target_changed,
        save_target_changed_before_write,
        screen_pick_error_closed,
        screen_pick_error_denied,
        screen_pick_error_invalid_color,
        screen_pick_error_native,
        screen_pick_error_portal,
        screen_pick_error_unsupported,
        screen_pick_prompt,
        status_document,
        status_no_image,
        status_shape,
        tab_unsaved,
        tga_image,
        tiff_image,
        untitled,
        untitled_numbered,
        webp_image,
        window_title,
    }
}

// Keep REQUIRED_KEYS in catalog order for the schema checks.
#[cfg(test)]
const fn merge_catalog_keys<const N: usize>() -> [&'static str; N] {
    let mut sorted = [""; N];
    let (mut ui, mut rust, mut index) = (0, 0, 0);
    while index < N {
        if rust == RUST_CATALOG_KEYS.len()
            || (ui < UI_CATALOG_KEYS.len()
                && key_before(
                    UI_CATALOG_KEYS[ui].as_bytes(),
                    RUST_CATALOG_KEYS[rust].as_bytes(),
                ))
        {
            sorted[index] = UI_CATALOG_KEYS[ui];
            ui += 1;
        } else {
            sorted[index] = RUST_CATALOG_KEYS[rust];
            rust += 1;
        }
        index += 1;
    }
    sorted
}

#[cfg(test)]
const fn key_before(mut left: &[u8], mut right: &[u8]) -> bool {
    while let ([a, left_tail @ ..], [b, right_tail @ ..]) = (left, right) {
        if *a != *b {
            return *a < *b;
        }
        left = left_tail;
        right = right_tail;
    }
    left.is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleSelection {
    requested: Vec<String>,
    resolved: SupportedLocale,
    pseudo: Option<PseudoLocale>,
}

/// Immutable, validated presentation text for one resolved locale.
///
/// Platform adapters receive this narrow capability instead of reading locale
/// environment variables or parsing catalogs themselves.
#[derive(Clone)]
pub(super) struct Localizer {
    tag: &'static str,
    values: Rc<BTreeMap<String, String>>,
    fallback: Rc<BTreeMap<String, String>>,
    rules: Option<Rc<PluralRules>>,
    numbers: Option<Rc<DecimalFormatter>>,
}

impl Localizer {
    pub(super) fn new(selection: &LocaleSelection) -> Self {
        let fallback = Rc::new(catalog(FALLBACK));
        let values = if let Some(pseudo) = selection.pseudo {
            Rc::new(pseudo.catalog(&fallback))
        } else if selection.resolved.tag() == FALLBACK.tag() {
            Rc::clone(&fallback)
        } else {
            Rc::new(catalog(selection.resolved))
        };
        Self {
            tag: selection
                .pseudo
                .map_or(selection.resolved.tag(), PseudoLocale::tag),
            rules: cardinal_rules(selection.resolved.tag()).map(Rc::new),
            numbers: decimal_formatter(selection.resolved.tag()).map(Rc::new),
            values,
            fallback,
        }
    }

    /// Whether the selected catalog requests right-to-left layout.
    #[cfg_attr(not(test), expect(dead_code, reason = "reserved for layout mirroring"))]
    pub(super) fn is_rtl(&self) -> bool {
        self.tag == PseudoLocale::Rtl.tag()
    }

    pub(super) fn text<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(value) = self.values.get(key) {
            return value;
        }
        debug_assert!(false, "missing {} catalog key {key}", self.tag);
        self.fallback.get(key).map(String::as_str).unwrap_or(key)
    }

    pub(super) fn format(&self, key: &str, arguments: &[(&str, &str)]) -> String {
        self.render(key, self.text(key), arguments)
    }

    /// Formats a signed integer with the resolved locale's grouping rules.
    pub(super) fn integer(&self, value: i64) -> String {
        self.format_number(&Decimal::from(value))
    }

    /// Rounds to at most the requested fraction digits and trims trailing zeros.
    pub(super) fn decimal(&self, value: f64, max_fraction_digits: u8) -> String {
        // Preserve Rust's rounding at ties when converting the binary float to ICU input.
        let rounded = format!(
            "{value:.precision$}",
            precision = usize::from(max_fraction_digits)
        );
        let Ok(mut number) = rounded.parse::<Decimal>() else {
            return rounded;
        };
        number.trim_end();
        self.format_number(&number)
    }

    fn format_number(&self, number: &Decimal) -> String {
        match &self.numbers {
            Some(formatter) => formatter.format(number).to_string(),
            None => number.to_string(),
        }
    }

    /// Selects a cardinal form. Supply the display value for `{count}` in arguments.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "reserved for the first plural message")
    )]
    pub(super) fn plural(&self, base: &str, count: u64, arguments: &[(&str, &str)]) -> String {
        let category = self
            .rules
            .as_ref()
            .map_or(PluralCategory::Other, |rules| rules.category_for(count));
        let key = plural_key(base, category);
        let other = format!("{base}_other");
        let template = self
            .values
            .get(&key)
            .or_else(|| self.values.get(&other))
            // English uses one only for 1, even if the resolved language uses it for 21.
            .or_else(|| match count {
                1 => self.fallback.get(&format!("{base}_one")),
                _ => None,
            })
            .or_else(|| self.fallback.get(&other));
        match template {
            Some(value) => self.render(&key, value, arguments),
            None => other,
        }
    }

    fn render(&self, key: &str, template: &str, arguments: &[(&str, &str)]) -> String {
        let expected = placeholder_names(template);
        debug_assert!(
            expected.is_ok(),
            "invalid {} catalog key {key}: {expected:?}",
            self.tag
        );
        let expected = expected.unwrap_or_default();
        let supplied: BTreeSet<&str> = arguments.iter().map(|(name, _)| *name).collect();
        debug_assert_eq!(
            supplied.len(),
            arguments.len(),
            "duplicate argument for catalog key {key}"
        );
        debug_assert_eq!(
            supplied,
            expected.iter().map(String::as_str).collect(),
            "arguments do not match placeholders for {} catalog key {key}",
            self.tag
        );
        format_template(template, arguments)
    }
}

fn decimal_formatter(tag: &str) -> Option<DecimalFormatter> {
    let prefs = DecimalFormatterPreferences::from_locale_strict(&tag.parse().ok()?).ok()?;
    DecimalFormatter::try_new(prefs, Default::default()).ok()
}

fn cardinal_rules(tag: &str) -> Option<PluralRules> {
    let prefs = PluralRulesPreferences::from_locale_strict(&tag.parse().ok()?).ok()?;
    PluralRules::try_new_cardinal(prefs).ok()
}

fn plural_key(base: &str, category: PluralCategory) -> String {
    let suffix = match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    };
    format!("{base}_{suffix}")
}

fn format_template(template: &str, arguments: &[(&str, &str)]) -> String {
    let mut value = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        value.push_str(&rest[..open]);
        let placeholder = &rest[open + 1..];
        let Some(close) = placeholder.find('}') else {
            value.push_str(&rest[open..]);
            return value;
        };
        let name = &placeholder[..close];
        let Some(replacement) = arguments
            .iter()
            .find_map(|(candidate, value)| (*candidate == name).then_some(*value))
        else {
            value.push_str(&rest[open..]);
            return value;
        };
        value.push_str(replacement);
        rest = &placeholder[close + 1..];
    }
    value.push_str(rest);
    value
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum PlaceholderError {
    #[error("closing brace has no opening brace")]
    Unopened,
    #[error("placeholder has no closing brace")]
    Unclosed,
    #[error("invalid placeholder name {{{0}}}")]
    InvalidName(String),
}

fn placeholder_names(template: &str) -> Result<BTreeSet<String>, PlaceholderError> {
    let mut names = BTreeSet::new();
    let mut rest = template;
    while let Some(open) = rest.find(['{', '}']) {
        if rest.as_bytes()[open] == b'}' {
            return Err(PlaceholderError::Unopened);
        }
        let placeholder = &rest[open + 1..];
        let close = placeholder.find('}').ok_or(PlaceholderError::Unclosed)?;
        let name = &placeholder[..close];
        if name.is_empty()
            || !name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character == '_')
        {
            return Err(PlaceholderError::InvalidName(name.to_owned()));
        }
        names.insert(name.to_owned());
        rest = &placeholder[close + 1..];
    }
    Ok(names)
}

pub fn select_preferred<I, S>(requested: I) -> LocaleSelection
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let requested: Vec<String> = requested
        .into_iter()
        .map(|value| value.as_ref().trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect();
    let resolved = requested
        .iter()
        .find_map(|value| supported_locale(value, LOCALES))
        .unwrap_or(FALLBACK);
    LocaleSelection {
        requested,
        resolved,
        pseudo: None,
    }
}

// Only the explicit environment override may opt into generated catalogs.
fn select_override(tag: &str) -> LocaleSelection {
    let mut selection = select_preferred([tag]);
    if let Some(pseudo) = PseudoLocale::from_tag(tag.trim()) {
        // Both generated catalogs use English plural forms and number formatting.
        selection.resolved = FALLBACK;
        selection.pseudo = Some(pseudo);
    }
    selection
}

pub fn system_selection() -> LocaleSelection {
    if let Ok(override_locale) = std::env::var("HOSHI_LOCALE")
        && !override_locale.trim().is_empty()
    {
        return select_override(&override_locale);
    }
    select_preferred(sys_locale::get_locales())
}

fn catalog(locale: SupportedLocale) -> BTreeMap<String, String> {
    let values = merge_catalog(locale.catalog);
    debug_assert!(
        values.is_ok(),
        "invalid embedded {} catalog: {values:?}",
        locale.tag()
    );
    values.unwrap_or_default()
}

fn merge_catalog(areas: &[(&str, &str)]) -> Result<BTreeMap<String, String>, serde_json::Error> {
    let mut values = BTreeMap::new();
    for (_, source) in areas {
        for (key, value) in parse_catalog(source)? {
            values.entry(key).or_insert(value);
        }
    }
    Ok(values)
}

// Deserializing string values rejects malformed catalogs atomically. Callers
// retain the existing locale/key fallback when this returns an error.
fn parse_catalog(source: &str) -> Result<BTreeMap<String, String>, serde_json::Error> {
    serde_json::from_str(source)
}

pub fn apply(ui: &AppWindow, localizer: &Localizer) {
    apply_translations(ui.global::<Translations>(), localizer);
}

/// Applies the selected catalog to the floating Layers host.
pub fn apply_layers(ui: &LayersWindow, localizer: &Localizer) {
    apply_translations(ui.global::<Translations>(), localizer);
}

/// Applies the selected catalog to the floating Tools host.
pub(super) fn apply_tools(ui: &crate::ToolsWindow, localizer: &Localizer) {
    apply_translations(ui.global::<Translations>(), localizer);
}

pub fn apply_history(ui: &HistoryWindow, localizer: &Localizer) {
    apply_translations(ui.global::<Translations>(), localizer);
}

pub fn apply_colors(ui: &ColorPickerWindow, localizer: &Localizer) {
    apply_translations(ui.global::<Translations>(), localizer);
}

fn menu_text(raw: &str, keep_markers: bool) -> String {
    if keep_markers {
        return raw.to_owned();
    }
    let mut chars = raw.chars().peekable();
    let mut title = String::with_capacity(raw.len());
    while let Some(ch) = chars.next() {
        if ch != '&' || chars.next_if_eq(&'&').is_some() {
            title.push(ch);
        }
    }
    title
}

fn apply_translations(translations: Translations<'_>, localizer: &Localizer) {
    let text = |key: &str| -> slint::SharedString {
        let raw = localizer.text(key);
        if key.starts_with("menu_") {
            menu_text(raw, cfg!(windows)).into()
        } else {
            raw.into()
        }
    };
    apply_catalog(&translations, text);
    translations.set_locale(localizer.tag.into());
    let names = KeyNames {
        ctrl: localizer.text("key_ctrl"),
        shift: localizer.text("key_shift"),
        alt: localizer.text("key_alt"),
        enter: localizer.text("key_enter"),
        escape: localizer.text("key_escape"),
        tab: localizer.text("key_tab"),
        delete: localizer.text("key_delete"),
        backspace: localizer.text("key_backspace"),
        page_up: localizer.text("key_page_up"),
        page_down: localizer.text("key_page_down"),
    };
    let hint = |command| shortcuts::label(command, &names).unwrap_or_default().into();
    translations.set_hint_zoom_in(hint(Command::Zoom(Zoom::In)));
    translations.set_hint_zoom_out(hint(Command::Zoom(Zoom::Out)));
    translations.set_hint_zoom_window(hint(Command::Zoom(Zoom::Window)));
    translations.set_hint_actual_size(hint(Command::Zoom(Zoom::Actual)));
    translations.set_hint_layer_add(hint(Command::Layer(LayerCommand::Add)));
    translations.set_hint_layer_delete(hint(Command::Layer(LayerCommand::Delete)));
    translations.set_hint_layer_duplicate(hint(Command::Layer(LayerCommand::Duplicate)));
    translations.set_hint_layer_merge(hint(Command::Layer(LayerCommand::MergeDown)));
    translations.set_hint_layer_move_up(hint(Command::Layer(LayerCommand::MoveUp)));
    translations.set_hint_layer_move_down(hint(Command::Layer(LayerCommand::MoveDown)));
    translations.set_hint_layer_properties(hint(Command::Layer(LayerCommand::Properties)));
    translations.set_hint_undo(hint(Command::Undo));
    translations.set_hint_redo(hint(Command::Redo));
    translations.set_hint_commit(hint(Command::Commit { deselect: true }));
    translations.set_hint_switch_color_slot(hint(Command::SwitchColorSlot));
    translations.set_hint_swap_colors(hint(Command::SwapColors));
    translations.set_hint_reset_colors(hint(Command::ResetColors));
    translations.set_hint_tools(hint(Command::TogglePanel(Panel::Tools)));
    let tool_hint = |tool: ToolId| {
        hint(Command::Tool {
            letter: tool.shortcut(),
            reverse: false,
        })
    };
    translations.set_hint_paintbrush(tool_hint(ToolId::Paintbrush));
    translations.set_hint_eraser(tool_hint(ToolId::Eraser));
    translations.set_hint_color_picker(tool_hint(ToolId::ColorPicker));
    translations.set_hint_move_pixels(tool_hint(ToolId::MovePixels));
    translations.set_hint_rectangle_select(tool_hint(ToolId::RectangleSelect));
    translations.set_hint_lasso_select(tool_hint(ToolId::LassoSelect));
    translations.set_hint_ellipse_select(tool_hint(ToolId::EllipseSelect));
    translations.set_hint_magic_wand(tool_hint(ToolId::MagicWand));
    translations.set_hint_paint_bucket(tool_hint(ToolId::PaintBucket));
    translations.set_hint_line_curve(tool_hint(ToolId::LineCurve));
    translations.set_hint_shapes(tool_hint(ToolId::Shapes));
    translations.set_hint_history(hint(Command::TogglePanel(Panel::History)));
    translations.set_hint_layers(hint(Command::TogglePanel(Panel::Layers)));
    translations.set_hint_colors(hint(Command::TogglePanel(Panel::Colors)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu_groups() -> BTreeMap<String, Vec<String>> {
        let source = include_str!("../ui/main-window.slint").replace("\r\n", "\n");
        let (_, menu_bar) = source.split_once("    MenuBar {\n").unwrap();
        let mut lines = menu_bar.lines().take_while(|line| *line != "    }");
        // Menus are nested by indentation. Dynamic recent paths have no catalog key.
        let mut parents: Vec<(usize, String)> = Vec::new();
        let mut groups = BTreeMap::<String, Vec<String>>::new();
        while let Some(line) = lines.next() {
            let declaration = line.trim_start();
            let is_menu = declaration.starts_with("Menu {");
            if !is_menu && !declaration.starts_with("MenuItem {") {
                continue;
            }
            let depth = line.len() - declaration.len();
            while parents
                .last()
                .is_some_and(|(parent_depth, _)| *parent_depth >= depth)
            {
                parents.pop();
            }
            let (_, title) = declaration
                .split_once("title: Translations.")
                .or_else(|| {
                    lines
                        .next()
                        .and_then(|line| line.split_once("title: Translations."))
                })
                .unwrap();
            let key = title.split_once(';').unwrap().0.replace('-', "_");
            let group = parents.last().map_or("", |(_, parent)| parent);
            groups
                .entry(group.to_owned())
                .or_default()
                .push(key.clone());
            if is_menu {
                parents.push((depth, key));
            }
        }
        groups
    }

    #[test]
    fn menu_access_keys_are_unique_within_each_menu() {
        let groups = menu_groups();
        let title_keys: BTreeSet<_> = groups.values().flatten().map(String::as_str).collect();
        for locale in LOCALES {
            let values = catalog(locale);
            let tag = locale.tag();
            let catalog_keys: BTreeSet<_> = values
                .keys()
                .map(String::as_str)
                .filter(|key| key.starts_with("menu_"))
                .collect();
            assert_eq!(title_keys, catalog_keys);
            for keys in groups.values() {
                let mut letters = BTreeSet::new();
                for key in keys {
                    let mut chars = values[key].chars().peekable();
                    let mut marker = None;
                    while let Some(ch) = chars.next() {
                        if ch == '&' && chars.next_if_eq(&'&').is_none() {
                            let letter = chars.next().filter(|letter| {
                                if tag == FALLBACK.tag() && key == "menu_layer_rotate_180" {
                                    *letter == '1'
                                } else {
                                    letter.is_alphabetic()
                                }
                            });
                            assert!(letter.is_some() && marker.is_none(), "{tag}: {key}");
                            marker = letter;
                        }
                    }
                    let letter = marker.unwrap_or_else(|| panic!("{tag}: missing marker in {key}"));
                    assert!(
                        letters.insert(letter.to_lowercase().collect::<String>()),
                        "{tag}: duplicate marker in {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn menu_text_strips_markers_and_preserves_literal_ampersands() {
        assert_eq!(menu_text("&Open && &Save", false), "Open & Save");
        assert_eq!(menu_text("&Open && &Save", true), "&Open && &Save");
        assert_eq!(menu_text("Plain", false), "Plain");
    }

    #[test]
    fn loaded_menu_titles_follow_platform_marker_rules() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        for locale in LOCALES.iter().map(locales::LocaleInfo::tag) {
            let localizer = Localizer::new(&select_preferred([locale]));
            apply(&window, &localizer);
            let translations = window.global::<Translations>();
            let titles = loaded_menu_titles(&translations);
            assert_eq!(
                titles.keys().copied().collect::<BTreeSet<_>>(),
                UI_CATALOG_KEYS
                    .iter()
                    .copied()
                    .filter(|key| key.starts_with("menu_"))
                    .collect::<BTreeSet<_>>()
            );
            for (key, title) in titles {
                assert_eq!(
                    title.as_str(),
                    menu_text(localizer.text(key), cfg!(windows)),
                    "{locale}: {key}"
                );
                if !cfg!(windows) {
                    assert!(!title.contains('&'), "{locale}: {key}");
                }
            }
            assert_eq!(translations.get_save().as_str(), localizer.text("save"));
            assert_eq!(translations.get_undo().as_str(), localizer.text("undo"));
            assert_eq!(translations.get_redo().as_str(), localizer.text("redo"));
            assert_eq!(
                translations.get_clear_recent().as_str(),
                localizer.text("clear_recent")
            );
            assert_eq!(
                translations.get_crop_to_selection().as_str(),
                localizer.text("crop_to_selection")
            );
        }
    }

    #[test]
    fn slint_string_properties_match_the_catalog() {
        let computed = [
            "hint-actual-size",
            "hint-color-picker",
            "hint-colors",
            "hint-commit",
            "hint-eraser",
            "hint-history",
            "hint-layer-add",
            "hint-layer-delete",
            "hint-layer-duplicate",
            "hint-layer-merge",
            "hint-layer-move-up",
            "hint-layer-move-down",
            "hint-layer-properties",
            "hint-layers",
            "hint-move-pixels",
            "hint-rectangle-select",
            "hint-lasso-select",
            "hint-ellipse-select",
            "hint-magic-wand",
            "hint-paint-bucket",
            "hint-paintbrush",
            "hint-redo",
            "hint-reset-colors",
            "hint-line-curve",
            "hint-shapes",
            "hint-swap-colors",
            "hint-switch-color-slot",
            "hint-tools",
            "hint-undo",
            "hint-zoom-in",
            "hint-zoom-out",
            "hint-zoom-window",
            "locale",
        ];
        let expected: BTreeSet<_> = UI_CATALOG_KEYS
            .iter()
            .map(|key| key.replace('_', "-"))
            .chain(computed.map(str::to_owned))
            .collect();
        let source = include_str!("../ui/localization.slint");
        let tokens: Vec<_> = source
            .lines()
            .flat_map(|line| {
                line.split_once("//")
                    .map_or(line, |(code, _)| code)
                    .split_whitespace()
            })
            .collect();
        let actual: BTreeSet<_> = tokens
            .windows(4)
            .filter_map(|parts| match parts {
                ["in-out", "property", "<string>", name] => {
                    Some(name.trim_end_matches([';', ':']).to_owned())
                }
                _ => None,
            })
            .collect();

        let extra: Vec<_> = actual.difference(&expected).collect();
        let missing: Vec<_> = expected.difference(&actual).collect();
        assert!(
            extra.is_empty() && missing.is_empty(),
            "extra Slint translation properties: {extra:?}; missing properties: {missing:?}"
        );
    }

    fn validate_catalog(locale: SupportedLocale, values: &BTreeMap<String, String>) {
        validate_messages(locale.tag(), values, &catalog(FALLBACK), REQUIRED_KEYS);
    }

    fn validate_messages(
        tag: &str,
        values: &BTreeMap<String, String>,
        english_entries: &BTreeMap<String, String>,
        required: &[&str],
    ) {
        // Register a family once by its base. English defines which keys expand.
        let bases: BTreeSet<_> = english_entries
            .keys()
            .map(|key| match key.rsplit_once('_') {
                Some((base, suffix)) if PluralCategory::get_for_cldr_string(suffix).is_some() => {
                    assert!(
                        english_entries.contains_key(&format!("{base}_other")),
                        "missing en-US catalog key {base}_other"
                    );
                    base
                }
                _ => key.as_str(),
            })
            .collect();
        assert_eq!(bases.into_iter().collect::<Vec<_>>(), required);
        let rules = cardinal_rules(tag).expect("cardinal rules for catalog locale");
        let mut schema = BTreeMap::new();
        for &key in required {
            let other = format!("{key}_other");
            if let Some(reference) = english_entries.get(&other) {
                for category in rules.categories() {
                    schema.insert(plural_key(key, category), reference);
                }
            } else {
                schema.insert(key.to_owned(), &english_entries[key]);
            }
        }
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            schema.keys().collect::<Vec<_>>(),
            "embedded {tag} catalog does not match the required schema"
        );
        for (key, value) in values {
            let actual = placeholder_names(value)
                .unwrap_or_else(|error| panic!("invalid {tag} catalog key {key}: {error}"));
            let reference = schema[key];
            let expected = placeholder_names(reference)
                .unwrap_or_else(|error| panic!("invalid en-US catalog key {key}: {error}"));
            assert_eq!(
                actual, expected,
                "placeholder schema differs for {tag} catalog key {key}"
            );
        }
    }

    fn plural_messages(forms: &[&str]) -> BTreeMap<String, String> {
        forms
            .iter()
            .map(|form| (format!("items_{form}"), format!("{{count}} {form}")))
            .collect()
    }

    #[test]
    fn numbers_use_resolved_locale_and_trim_fraction_zeros() {
        let en = Localizer::new(&select_preferred(["en-US"]));
        assert_eq!(en.integer(1234), "1,234");
        assert_eq!(en.integer(-1234), "-1,234");
        assert_eq!(en.decimal(0.125, 3), "0.125");
        assert_eq!(en.decimal(0.5, 3), "0.5");

        let es = Localizer::new(&select_preferred(["es-ES"]));
        let prefs =
            DecimalFormatterPreferences::from_locale_strict(&"es-ES".parse().unwrap()).unwrap();
        let formatter = DecimalFormatter::try_new(prefs, Default::default()).unwrap();
        let expected = formatter.format(&"1234.5".parse().unwrap()).to_string();
        assert_eq!(es.decimal(1234.5, 1), expected);
        // Spanish uses a decimal comma and groups five-digit integers with a period.
        assert_eq!(es.decimal(12345.5, 3), "12.345,5");
    }

    fn plural_localizer(tag: &str, forms: &[&str]) -> Localizer {
        Localizer {
            tag: FALLBACK.tag(),
            rules: Some(Rc::new(cardinal_rules(tag).unwrap())),
            numbers: None,
            values: Rc::new(plural_messages(forms)),
            fallback: Rc::new(plural_messages(&["one", "other"])),
        }
    }

    #[test]
    fn plural_selects_cardinal_forms_and_formats_the_supplied_count() {
        let check = |tag: &str, forms: &[&str], cases: &[(u64, &str)]| {
            let localizer = plural_localizer(tag, forms);
            validate_messages(tag, &localizer.values, &localizer.fallback, &["items"]);
            for &(count, form) in cases {
                let display = format!("[{count}]");
                assert_eq!(
                    localizer.plural("items", count, &[("count", &display)]),
                    format!("{display} {form}"),
                    "{tag}"
                );
            }
        };
        check(
            "en-US",
            &["one", "other"],
            &[(1, "one"), (0, "other"), (2, "other")],
        );
        check(
            "ru",
            &["one", "few", "many", "other"],
            &[
                (1, "one"),
                (2, "few"),
                (5, "many"),
                (21, "one"),
                (11, "many"),
            ],
        );
        check(
            "ja",
            &["other"],
            &[
                (0, "other"),
                (1, "other"),
                (2, "other"),
                (u64::MAX, "other"),
            ],
        );
    }

    #[test]
    fn plural_prefers_local_other_then_uses_english_cardinal_rules() {
        let localizer = plural_localizer("ru", &["other"]);
        assert_eq!(localizer.plural("items", 1, &[("count", "1")]), "1 other");
        let missing = plural_localizer("ru", &[]);
        assert_eq!(missing.plural("items", 1, &[("count", "1")]), "1 one");
        assert_eq!(missing.plural("items", 21, &[("count", "21")]), "21 other");
    }

    #[test]
    #[should_panic(expected = "embedded ru catalog does not match the required schema")]
    fn plural_validator_rejects_missing_few() {
        let localizer = plural_localizer("ru", &["one", "many", "other"]);
        validate_messages("ru", &localizer.values, &localizer.fallback, &["items"]);
    }

    #[test]
    #[should_panic(expected = "missing en-US catalog key items_other")]
    fn plural_validator_requires_english_other() {
        let values = plural_messages(&["one"]);
        validate_messages("en-US", &values, &values, &["items"]);
    }

    #[test]
    #[should_panic(expected = "embedded ja catalog does not match the required schema")]
    fn plural_validator_rejects_extra_one() {
        let localizer = plural_localizer("ja", &["one", "other"]);
        validate_messages("ja", &localizer.values, &localizer.fallback, &["items"]);
    }

    #[test]
    fn every_catalog_matches_the_required_keys_and_placeholder_schema() {
        for locale in LOCALES {
            validate_catalog(locale, &catalog(locale));
        }
    }

    #[test]
    fn catalog_areas_merge_atomically_in_registry_order() {
        let first = ("first", r#"{"a":"first"}"#);
        let second = ("second", r#"{"a":"second","b":"second"}"#);
        let values = merge_catalog(&[first, second]).unwrap();
        assert_eq!(values["a"], "first");
        assert_eq!(values["b"], "second");
        assert!(merge_catalog(&[first, ("broken", "{")]).is_err());
    }

    #[test]
    fn malformed_catalogs_use_an_empty_release_fallback_without_panicking() {
        for source in ["{", "[]", "null", r#"{"valid":"text","invalid":1}"#] {
            // This is the same release fallback used after catalog's debug assertion.
            let values = parse_catalog(source).unwrap_or_default();
            assert!(values.is_empty(), "{source}");
        }
        assert_eq!(
            parse_catalog(r#"{"valid":"text"}"#).unwrap()["valid"],
            "text"
        );
    }

    #[test]
    #[should_panic(expected = "embedded es-ES catalog does not match the required schema")]
    fn catalog_validator_rejects_a_key_mismatch() {
        let spanish = select_preferred(["es-ES"]).resolved;
        let mut values = catalog(spanish);
        values.remove("activate_document");
        validate_catalog(spanish, &values);
    }

    #[test]
    #[should_panic(
        expected = "placeholder schema differs for es-ES catalog key save_failed_preserved"
    )]
    fn catalog_validator_rejects_a_placeholder_mismatch() {
        let spanish = select_preferred(["es-ES"]).resolved;
        let mut values = catalog(spanish);
        values.insert("save_failed_preserved".to_owned(), "{path}".to_owned());
        validate_catalog(spanish, &values);
    }

    #[test]
    fn placeholder_errors_preserve_the_failure_kind_and_invalid_name() {
        assert_eq!(
            placeholder_names("missing {close"),
            Err(PlaceholderError::Unclosed)
        );
        assert_eq!(
            placeholder_names("stray close}"),
            Err(PlaceholderError::Unopened)
        );
        assert_eq!(
            placeholder_names("bad {Error}"),
            Err(PlaceholderError::InvalidName("Error".into()))
        );
    }

    #[test]
    fn locale_selection_normalizes_tags_and_falls_back_deterministically() {
        assert_eq!(select_preferred(["es_MX"]).resolved.tag(), "es-ES");
        assert_eq!(select_preferred([" es-ES "]).resolved.tag(), "es-ES");
        assert_eq!(select_preferred(["en-GB"]).resolved.tag(), "en-US");
        assert_eq!(
            select_preferred(["invalid", "es-MX"]).resolved.tag(),
            "es-ES"
        );
        assert_eq!(select_preferred(["invalid"]).resolved.tag(), "en-US");
    }

    #[test]
    fn undo_tooltip_shows_the_shortcut_in_both_catalogs() {
        use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
        use slint::{ComponentHandle, LogicalPosition, LogicalSize, platform::WindowEvent};
        use std::time::Duration;

        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: false,
                renderer_name: Some("software".into()),
            },
        )))
        .unwrap();
        for locale in LOCALES.iter().map(locales::LocaleInfo::tag) {
            let window = AppWindow::new().unwrap();
            apply(&window, &Localizer::new(&select_preferred([locale])));
            window.set_can_undo(true);
            window.window().set_size(LogicalSize::new(1120., 850.));
            window.show().unwrap();
            window.window().take_snapshot().unwrap();
            let translations = window.global::<Translations>();
            let undo = translations.get_undo();
            let button = ElementHandle::find_by_accessible_label(&window, &undo)
                .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
                .unwrap();
            let origin = button.absolute_position();
            let size = button.size();
            window.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(
                    origin.x + size.width / 2.,
                    origin.y + size.height / 2.,
                ),
            });
            mock_elapsed_time(Duration::ZERO);
            mock_elapsed_time(Duration::from_millis(1000));
            window.window().take_snapshot().unwrap();
            let label = if cfg!(target_os = "macos") {
                "⌘Z"
            } else {
                "Ctrl+Z"
            };
            assert!(
                ElementHandle::find_by_accessible_label(&window, &format!("{undo} · {label}"))
                    .next()
                    .is_some()
            );
            window.hide().unwrap();
        }
    }

    #[test]
    fn pencil_hint_matches_the_tool_shortcut_in_every_catalog() {
        let shortcut = ToolId::Pencil.shortcut().to_ascii_uppercase().to_string();
        for locale in LOCALES {
            assert_eq!(catalog(locale)["hint_pencil"], shortcut, "{}", locale.tag());
        }
    }

    #[test]
    fn shape_option_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        let translations = window.global::<Translations>();
        assert_eq!(translations.get_bounds_width(), "Ancho de la forma");
        assert_eq!(translations.get_line_dash(), "Guiones");
        assert_eq!(translations.get_antialiasing(), "Suavizado");
    }

    #[test]
    fn brush_option_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        let translations = window.global::<Translations>();
        assert_eq!(translations.get_brush_hardness(), "Dureza");
        assert_eq!(translations.get_brush_spacing(), "Espaciado");
        assert_eq!(translations.get_brush_fill(), "Relleno");
        assert_eq!(translations.get_path_smoothing(), "Suavizado del trazo");
    }

    #[test]
    fn duplicate_layer_uses_the_spanish_copy_name() {
        use slint::Model;
        i_slint_backend_testing::init_no_event_loop();
        let app = crate::create_app_with_all_panels().unwrap();
        app.ui.invoke_layer_rename("Background".into());
        let text = Localizer::new(&select_preferred(["es-ES"]));
        apply(&app.ui, &text);
        crate::layers::bind(&app.ui, app.controller.clone(), &text);
        app.ui.invoke_layer_duplicate();
        assert_eq!(
            app.ui.get_layers_rows().row_data(0).unwrap().name,
            "Copia de Background"
        );
        assert_eq!(
            app.ui.global::<Translations>().get_layer_duplicate(),
            "Duplicar capa"
        );
    }

    #[test]
    fn color_window_labels_follow_the_selected_locale() {
        i_slint_backend_testing::init_no_event_loop();
        let window = ColorPickerWindow::new().unwrap();
        window.set_expanded(true);
        apply_colors(&window, &Localizer::new(&select_preferred(["es-ES"])));
        for label in [
            "Restaurar el color original",
            "Importar paleta",
            "Cerrar el panel de ajustes",
        ] {
            assert_eq!(
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .count(),
                1,
                "{label}"
            );
        }
    }

    #[test]
    fn image_dialog_labels_follow_the_selected_locale() {
        use slint::ComponentHandle;
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        apply(&window, &Localizer::new(&select_preferred(["es-ES"])));
        window
            .window()
            .set_size(slint::LogicalSize::new(1120., 760.));
        window.show().unwrap();
        window.set_image_dialog_kind(crate::ImageDialog::CanvasSize);
        for label in [
            "Aplicar la configuración de imagen",
            "Anclaje del lienzo Arriba a la izquierda",
            "Relleno del fondo de la imagen",
        ] {
            assert_eq!(
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .count(),
                1,
                "{label}"
            );
        }
    }

    #[test]
    fn every_catalog_has_the_same_nonempty_keys() {
        for locale in LOCALES {
            let values = catalog(locale);
            validate_catalog(locale, &values);
            assert!(
                values.values().all(|value| !value.trim().is_empty()),
                "{}",
                locale.tag()
            );
        }
    }

    #[test]
    fn formatting_replaces_named_arguments_without_reinterpreting_values() {
        let localizer = Localizer::new(&select_preferred(["en-US"]));
        let rendered = localizer.format(
            "save_failed_preserved",
            &[
                ("path", "{error}.png"),
                ("error", "disk {path} unavailable"),
            ],
        );
        assert!(rendered.contains("{error}.png"));
        assert!(rendered.contains("disk {path} unavailable"));
    }

    #[test]
    fn formatting_preserves_remaining_template_when_arguments_or_braces_are_missing() {
        assert_eq!(
            format_template(
                "Saved {path}: {missing}; {error}",
                &[("path", "a.png"), ("error", "disk")]
            ),
            "Saved a.png: {missing}; {error}"
        );
        assert_eq!(
            format_template("Saved {path}: {unclosed", &[("path", "a.png")]),
            "Saved a.png: {unclosed"
        );
    }

    #[test]
    fn placeholder_schema_rejects_malformed_names_and_braces() {
        assert!(placeholder_names("missing {close").is_err());
        assert!(placeholder_names("stray close}").is_err());
        assert!(placeholder_names("bad {Error}").is_err());
        assert_eq!(
            placeholder_names("{path}: {error}; again {path}").unwrap(),
            BTreeSet::from(["error".to_owned(), "path".to_owned()])
        );
    }
}
