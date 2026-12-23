// What codec.rs needs of FFmpeg's libraries: H.264 made from a window's
// pictures, and pictures for a window made from H.264, each at once. Their
// structs change between versions, so C reads them.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavfilter/avfilter.h>
#include <libavfilter/buffersink.h>
#include <libavfilter/buffersrc.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_drm.h>
#include <libavutil/log.h>
#include <libavutil/opt.h>
#include <libswscale/swscale.h>

// What `Way` is in codec.rs.
enum {
    ENC_VAAPI = 0,
    ENC_NVENC = 1,
    ENC_X264 = 2,
};

typedef struct VeronEncoder {
    AVCodecContext *ctx;
    AVBufferRef *hwdev;
    AVBufferRef *hwframes;
    AVFrame *sw;
    AVFrame *hw;
    AVPacket *pkt;
    struct SwsContext *sws;
    int width;
    int height;
    int is_vaapi;
} VeronEncoder;

static struct SwsContext *make_sws(
    int src_w, int src_h, enum AVPixelFormat src_fmt, int src_full,
    int dst_w, int dst_h, enum AVPixelFormat dst_fmt, int dst_full
) {
    struct SwsContext *sws = sws_alloc_context();
    if (!sws) return NULL;
    av_opt_set_int(sws, "srcw", src_w, 0);
    av_opt_set_int(sws, "srch", src_h, 0);
    av_opt_set_int(sws, "src_format", src_fmt, 0);
    av_opt_set_int(sws, "dstw", dst_w, 0);
    av_opt_set_int(sws, "dsth", dst_h, 0);
    av_opt_set_int(sws, "dst_format", dst_fmt, 0);
    av_opt_set_int(sws, "sws_flags", SWS_FAST_BILINEAR, 0);
    av_opt_set_int(sws, "threads", 4, 0);
    if (sws_init_context(sws, NULL, NULL) < 0) {
        sws_freeContext(sws);
        return NULL;
    }
    const int *coeff = sws_getCoefficients(SWS_CS_ITU709);
    sws_setColorspaceDetails(
        sws, coeff, src_full, coeff, dst_full, 0, 1 << 16, 1 << 16
    );
    return sws;
}

static void keep(void *rows, uint8_t *data) {
    (void)rows;
    (void)data;
}

// Rows of BGRA that are not ours, as a frame. Its threads each take some of
// the rows only from one of these.
static AVFrame *wrap(uint8_t *rows, int stride, int width, int height) {
    AVFrame *f = av_frame_alloc();
    if (!f) return NULL;
    f->format = AV_PIX_FMT_BGRA;
    f->width = width;
    f->height = height;
    f->data[0] = rows;
    f->linesize[0] = stride;
    f->buf[0] = av_buffer_create(rows, (size_t)stride * height, keep, NULL, 0);
    if (!f->buf[0]) av_frame_free(&f);
    return f;
}

void veron_enc_free(VeronEncoder *e) {
    if (!e) return;
    if (e->sws) sws_freeContext(e->sws);
    av_packet_free(&e->pkt);
    av_frame_free(&e->hw);
    av_frame_free(&e->sw);
    avcodec_free_context(&e->ctx);
    av_buffer_unref(&e->hwframes);
    av_buffer_unref(&e->hwdev);
    free(e);
}

VeronEncoder *veron_enc_new(
    int kind,
    const char *device,
    int width,
    int height,
    int rate,
    int bits
) {
    av_log_set_level(AV_LOG_ERROR);
    VeronEncoder *e = calloc(1, sizeof(*e));
    if (!e) return NULL;
    e->width = width;
    e->height = height;

    const char *name = kind == ENC_VAAPI ? "h264_vaapi"
                     : kind == ENC_NVENC ? "h264_nvenc"
                                         : "libx264";
    const AVCodec *codec = avcodec_find_encoder_by_name(name);
    if (!codec) goto fail;

    e->ctx = avcodec_alloc_context3(codec);
    if (!e->ctx) goto fail;

    AVCodecContext *c = e->ctx;
    c->width = width;
    c->height = height;
    c->time_base = (AVRational){1, 1000000};
    c->framerate = (AVRational){rate, 1};
    c->max_b_frames = 0;
    c->gop_size = 100000;
    c->bit_rate = bits;
    c->rc_max_rate = (int64_t)bits * 3 / 2;
    c->rc_buffer_size = bits;
    c->flags |= AV_CODEC_FLAG_GLOBAL_HEADER | AV_CODEC_FLAG_LOW_DELAY;
    c->color_primaries = AVCOL_PRI_BT709;
    c->color_trc = AVCOL_TRC_BT709;
    c->colorspace = AVCOL_SPC_BT709;
    c->color_range = AVCOL_RANGE_MPEG;

    AVDictionary *opts = NULL;
    enum AVPixelFormat sw_fmt = AV_PIX_FMT_YUV420P;

    if (kind == ENC_VAAPI) {
        if (!device || av_hwdevice_ctx_create(
                &e->hwdev, AV_HWDEVICE_TYPE_VAAPI, device, NULL, 0) < 0) {
            goto fail;
        }
        e->hwframes = av_hwframe_ctx_alloc(e->hwdev);
        if (!e->hwframes) goto fail;
        AVHWFramesContext *fc = (AVHWFramesContext *)e->hwframes->data;
        fc->format = AV_PIX_FMT_VAAPI;
        fc->sw_format = AV_PIX_FMT_NV12;
        fc->width = width;
        fc->height = height;
        fc->initial_pool_size = 4;
        if (av_hwframe_ctx_init(e->hwframes) < 0) goto fail;
        c->pix_fmt = AV_PIX_FMT_VAAPI;
        c->hw_frames_ctx = av_buffer_ref(e->hwframes);
        sw_fmt = AV_PIX_FMT_NV12;
        e->is_vaapi = 1;
        av_dict_set(&opts, "async_depth", "1", 0);
        av_dict_set(&opts, "rc_mode", "VBR", 0);
    } else if (kind == ENC_NVENC) {
        c->pix_fmt = AV_PIX_FMT_YUV420P;
        av_dict_set(&opts, "preset", "p3", 0);
        av_dict_set(&opts, "tune", "ull", 0);
        av_dict_set(&opts, "delay", "0", 0);
        av_dict_set(&opts, "rc", "vbr", 0);
        av_dict_set(&opts, "forced-idr", "1", 0);
    } else {
        c->pix_fmt = AV_PIX_FMT_YUV420P;
        av_dict_set(&opts, "preset", "veryfast", 0);
        av_dict_set(&opts, "tune", "zerolatency", 0);
        // A cut in the film is no reason for a whole picture.
        av_dict_set(&opts, "sc_threshold", "0", 0);
        av_dict_set(&opts, "forced-idr", "1", 0);
    }

    int err = avcodec_open2(c, codec, &opts);
    av_dict_free(&opts);
    if (err < 0 || c->extradata_size <= 0) goto fail;

    e->sw = av_frame_alloc();
    e->pkt = av_packet_alloc();
    if (!e->sw || !e->pkt) goto fail;
    e->sw->format = sw_fmt;
    e->sw->width = width;
    e->sw->height = height;
    e->sw->color_primaries = AVCOL_PRI_BT709;
    e->sw->color_trc = AVCOL_TRC_BT709;
    e->sw->colorspace = AVCOL_SPC_BT709;
    e->sw->color_range = AVCOL_RANGE_MPEG;
    if (av_frame_get_buffer(e->sw, 32) < 0) goto fail;

    if (e->is_vaapi) {
        e->hw = av_frame_alloc();
        if (!e->hw) goto fail;
    }

    e->sws = make_sws(width, height, AV_PIX_FMT_BGRA, 1, width, height, sw_fmt, 0);
    if (!e->sws) goto fail;

    return e;

fail:
    veron_enc_free(e);
    return NULL;
}

const uint8_t *veron_enc_extradata(const VeronEncoder *e, int *len) {
    *len = e->ctx->extradata_size;
    return e->ctx->extradata;
}

// Encode one BGRA frame. Returns 1 if a packet is ready in `out_data`/`out_len`,
// 0 if buffered, or < 0 on error.
int veron_enc_encode(
    VeronEncoder *e,
    const uint8_t *bgra,
    int64_t pts,
    int force_key,
    const uint8_t **out_data,
    int *out_len,
    int *out_key,
    int64_t *out_pts
) {
    av_packet_unref(e->pkt);
    if (av_frame_make_writable(e->sw) < 0) return -1;

    AVFrame *from = wrap((uint8_t *)bgra, e->width * 4, e->width, e->height);
    if (!from) return -1;
    int drawn = sws_scale_frame(e->sws, e->sw, from);
    av_frame_free(&from);
    if (drawn < 0) return -1;

    AVFrame *in = e->sw;
    if (e->is_vaapi) {
        av_frame_unref(e->hw);
        if (av_hwframe_get_buffer(e->hwframes, e->hw, 0) < 0) return -1;
        if (av_hwframe_transfer_data(e->hw, e->sw, 0) < 0) return -1;
        in = e->hw;
    }
    in->pts = pts;
    in->pict_type = force_key ? AV_PICTURE_TYPE_I : AV_PICTURE_TYPE_NONE;
    if (force_key) {
        in->flags |= AV_FRAME_FLAG_KEY;
    } else {
        in->flags &= ~AV_FRAME_FLAG_KEY;
    }

    if (avcodec_send_frame(e->ctx, in) < 0) return -1;
    int r = avcodec_receive_packet(e->ctx, e->pkt);
    if (r == AVERROR(EAGAIN)) return 0;
    if (r < 0) return -1;

    *out_data = e->pkt->data;
    *out_len = e->pkt->size;
    *out_key = (e->pkt->flags & AV_PKT_FLAG_KEY) ? 1 : 0;
    *out_pts = e->pkt->pts;
    return 1;
}

typedef struct VeronDecoder {
    AVCodecContext *ctx;
    AVBufferRef *hwdev;
    AVPacket *pkt;
    AVFrame *frame;
    // Turns the card's own pictures into BGRX for a window, on the card.
    AVFilterGraph *graph;
    AVFilterContext *in;
    AVFilterContext *out;
    int width;
    int height;
    struct SwsContext *sws;
    int sws_shape[4];
} VeronDecoder;

// A decoded picture, on the graphics card if `fd` is one, for as long as
// `hold` is not freed. The card has only a few, by the number `surface`.
typedef struct VeronPicture {
    AVFrame *hold;
    int64_t pts;
    uint64_t modifier;
    uint64_t surface;
    int32_t width;
    int32_t height;
    int32_t fd;
    uint32_t offset;
    uint32_t pitch;
} VeronPicture;

void veron_dec_free(VeronDecoder *d) {
    if (!d) return;
    sws_freeContext(d->sws);
    avfilter_graph_free(&d->graph);
    av_frame_free(&d->frame);
    av_packet_free(&d->pkt);
    avcodec_free_context(&d->ctx);
    av_buffer_unref(&d->hwdev);
    free(d);
}

static enum AVPixelFormat pick_vaapi(
    AVCodecContext *ctx, const enum AVPixelFormat *fmts
) {
    (void)ctx;
    for (const enum AVPixelFormat *p = fmts; *p != AV_PIX_FMT_NONE; p++) {
        if (*p == AV_PIX_FMT_VAAPI) return AV_PIX_FMT_VAAPI;
    }
    return fmts[0];
}

// `avcc` is an avcC box's contents. `device` is a render node, or NULL to
// decode on the processor.
VeronDecoder *veron_dec_new(const char *device, const uint8_t *avcc, int len) {
    av_log_set_level(AV_LOG_ERROR);
    VeronDecoder *d = calloc(1, sizeof(*d));
    if (!d) return NULL;

    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_H264);
    if (!codec) goto fail;
    d->ctx = avcodec_alloc_context3(codec);
    if (!d->ctx) goto fail;

    AVCodecContext *c = d->ctx;
    c->flags |= AV_CODEC_FLAG_LOW_DELAY;
    // Threads that take a picture each would hold as many back.
    c->thread_type = FF_THREAD_SLICE;
    c->thread_count = 4;
    if (device) {
        if (av_hwdevice_ctx_create(
                &d->hwdev, AV_HWDEVICE_TYPE_VAAPI, device, NULL, 0) < 0) {
            goto fail;
        }
        c->hw_device_ctx = av_buffer_ref(d->hwdev);
        c->get_format = pick_vaapi;
    }

    c->extradata = av_mallocz((size_t)len + AV_INPUT_BUFFER_PADDING_SIZE);
    if (!c->extradata) goto fail;
    memcpy(c->extradata, avcc, (size_t)len);
    c->extradata_size = len;
    if (avcodec_open2(c, codec, NULL) < 0) goto fail;

    d->pkt = av_packet_alloc();
    d->frame = av_frame_alloc();
    if (!d->pkt || !d->frame) goto fail;
    return d;

fail:
    veron_dec_free(d);
    return NULL;
}

// A window may keep one picture while others wait for their time.
#define POOL "16"

static int make_graph(VeronDecoder *d, const AVFrame *f) {
    avfilter_graph_free(&d->graph);
    d->width = f->width;
    d->height = f->height;
    d->graph = avfilter_graph_alloc();
    AVBufferSrcParameters *p = av_buffersrc_parameters_alloc();
    if (!d->graph || !p) goto fail;

    d->in = avfilter_graph_alloc_filter(
        d->graph, avfilter_get_by_name("buffer"), "in");
    if (!d->in) goto fail;
    p->format = f->format;
    p->width = f->width;
    p->height = f->height;
    p->time_base = (AVRational){1, 1000000};
#if LIBAVFILTER_VERSION_MAJOR >= 10
    // Before FFmpeg 7 the filters take these from each frame.
    p->color_space = f->colorspace;
    p->color_range = f->color_range;
#endif
    p->hw_frames_ctx = f->hw_frames_ctx;
    if (av_buffersrc_parameters_set(d->in, p) < 0) goto fail;
    if (avfilter_init_str(d->in, NULL) < 0) goto fail;

    AVFilterContext *scale;
    if (avfilter_graph_create_filter(
            &scale, avfilter_get_by_name("scale_vaapi"), "scale",
            "format=bgr0:out_range=pc:extra_hw_frames=" POOL,
            NULL, d->graph) < 0) goto fail;
    if (avfilter_graph_create_filter(
            &d->out, avfilter_get_by_name("buffersink"), "out",
            NULL, NULL, d->graph) < 0) goto fail;
    if (avfilter_link(d->in, 0, scale, 0) < 0) goto fail;
    if (avfilter_link(scale, 0, d->out, 0) < 0) goto fail;
    if (avfilter_graph_config(d->graph, NULL) < 0) goto fail;
    av_free(p);
    return 0;

fail:
    av_free(p);
    avfilter_graph_free(&d->graph);
    return -1;
}

// Have the picture as one that other programs' pictures are like, still on
// the card.
static int export(VeronDecoder *d, AVFrame *f, VeronPicture *out) {
    if ((!d->graph || d->width != f->width || d->height != f->height) &&
        make_graph(d, f) < 0) return -1;
    AVFrame *shown = av_frame_alloc(), *drm = av_frame_alloc();
    if (!shown || !drm) goto fail;
    if (av_buffersrc_add_frame_flags(d->in, f, AV_BUFFERSRC_FLAG_KEEP_REF) < 0) goto fail;
    if (av_buffersink_get_frame(d->out, shown) < 0) goto fail;
    drm->format = AV_PIX_FMT_DRM_PRIME;
    // It keeps the picture it is of.
    if (av_hwframe_map(drm, shown, AV_HWFRAME_MAP_READ) < 0) goto fail;
    const AVDRMFrameDescriptor *desc = (const AVDRMFrameDescriptor *)drm->data[0];
    if (desc->nb_objects != 1 || desc->nb_layers != 1 ||
        desc->layers[0].nb_planes != 1) goto fail;
    out->hold = drm;
    out->surface = (uint64_t)(uintptr_t)shown->data[3];
    out->fd = desc->objects[0].fd;
    out->modifier = desc->objects[0].format_modifier;
    out->offset = (uint32_t)desc->layers[0].planes[0].offset;
    out->pitch = (uint32_t)desc->layers[0].planes[0].pitch;
    av_frame_free(&shown);
    return 0;

fail:
    av_frame_free(&shown);
    av_frame_free(&drm);
    return -1;
}

// Decode one picture, whose parts each come after their length. With `card`
// it stays on the graphics card if it can. Returns 1 with a picture, 0 while
// there is none, and less if it cannot be decoded.
int veron_dec_decode(
    VeronDecoder *d, const uint8_t *data, int len, int64_t pts, int card,
    VeronPicture *out
) {
    av_packet_unref(d->pkt);
    if (av_new_packet(d->pkt, len) < 0) return -1;
    memcpy(d->pkt->data, data, (size_t)len);
    d->pkt->pts = d->pkt->dts = pts;
    if (avcodec_send_packet(d->ctx, d->pkt) < 0) return -1;
    av_frame_unref(d->frame);
    int r = avcodec_receive_frame(d->ctx, d->frame);
    if (r == AVERROR(EAGAIN)) return 0;
    if (r < 0) return -1;

    AVFrame *f = d->frame;
    *out = (VeronPicture){
        .pts = f->pts, .width = f->width, .height = f->height, .fd = -1,
    };
    if (f->format == AV_PIX_FMT_VAAPI) {
        if (card && export(d, f, out) == 0) return 1;
        AVFrame *here = av_frame_alloc();
        if (!here) return -1;
        if (av_hwframe_transfer_data(here, f, 0) < 0) {
            av_frame_free(&here);
            return -1;
        }
        here->color_range = f->color_range;
        out->hold = here;
        return 1;
    }
    out->hold = av_frame_clone(f);
    return out->hold ? 1 : -1;
}

// Draw a picture that is not on the card as BGRX rows, `stride` bytes apart.
// That is a multiple of 64, as what draws them takes many pixels at once.
int veron_dec_draw(
    VeronDecoder *d, const VeronPicture *p, uint8_t *to, int stride
) {
    const AVFrame *f = p->hold;
    int shape[4] = {
        f->width, f->height, f->format, f->color_range == AVCOL_RANGE_JPEG,
    };
    if (!d->sws || memcmp(d->sws_shape, shape, sizeof(shape))) {
        sws_freeContext(d->sws);
        d->sws = make_sws(
            f->width, f->height, f->format, shape[3],
            f->width, f->height, AV_PIX_FMT_BGRA, 1
        );
        if (!d->sws) return -1;
        memcpy(d->sws_shape, shape, sizeof(shape));
    }
    AVFrame *rows = wrap(to, stride, f->width, f->height);
    if (!rows) return -1;
    int drawn = sws_scale_frame(d->sws, rows, f);
    av_frame_free(&rows);
    return drawn < 0 ? -1 : 0;
}

void veron_picture_free(VeronPicture *p) {
    av_frame_free(&p->hold);
}
