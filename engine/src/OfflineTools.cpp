// Offline tools of the C ABI (no engine instance): whole-file decoding and
// tempo analysis of an arbitrary signal. Used by the stem separator, which
// runs on a worker thread of the host, never on the audio thread.

#include "liveplayer_engine.h"
#include "Analysis.h"
#include "SongLoader.h"

#include <juce_audio_formats/juce_audio_formats.h>

#include <CDSPResampler.h>

#include <cmath>
#include <cstring>
#include <exception>
#include <memory>
#include <string>

namespace
{
constexpr juce::int64 maxDecodeSeconds = 30 * 60;

void writeError (const std::string& message, char* error, size_t capacity)
{
    if (error == nullptr || capacity == 0)
        return;
    const auto n = std::min (message.size(), capacity - 1);
    std::memcpy (error, message.data(), n);
    error[n] = '\0';
}

lp_result decode (const char* pathUtf8, double sampleRate, lp_audio* out, std::string& err)
{
    const juce::File file (juce::String::fromUTF8 (pathUtf8));
    if (! file.existsAsFile())
    {
        err = "No se encuentra el archivo: " + std::string (pathUtf8);
        return LP_ERR_INVALID_ARGUMENT;
    }
    juce::AudioFormatManager formats;
    formats.registerBasicFormats();
    std::unique_ptr<juce::AudioFormatReader> reader (formats.createReaderFor (file));
    if (reader == nullptr)
    {
        err = "Formato no soportado o archivo dañado: " + file.getFileName().toStdString();
        return LP_ERR_INVALID_ARGUMENT;
    }
    const auto length = reader->lengthInSamples;
    if (length <= 0 || reader->sampleRate < 8000.0)
    {
        err = "El archivo no contiene audio válido: " + file.getFileName().toStdString();
        return LP_ERR_INVALID_ARGUMENT;
    }
    if (length > (juce::int64) (reader->sampleRate * maxDecodeSeconds))
    {
        err = "La canción es demasiado larga (máximo 30 minutos)";
        return LP_ERR_INVALID_ARGUMENT;
    }

    const int channels = juce::jmin (2, (int) reader->numChannels);
    juce::AudioBuffer<float> decoded (channels, (int) length);
    reader->read (&decoded, 0, (int) length, 0, true, channels > 1);

    // Same MP3 delay compensation as SongLoader, so separated stems line up
    // with the original file and with each other.
    juce::int64 start = 0, usable = length;
    if (file.hasFileExtension ("mp3"))
    {
        const auto gapless = liveplayer::readMp3GaplessInfo (file);
        if (gapless.valid)
        {
            start = gapless.encoderDelay + liveplayer::mp3DecoderDelay;
            usable = gapless.frames > 0 ? gapless.frames * gapless.samplesPerFrame - gapless.encoderDelay - gapless.encoderPadding
                                        : length - start;
        }
        else
        {
            start = liveplayer::mp3DecoderDelay;
            usable = length - start;
        }
        usable = juce::jlimit<juce::int64> (0, length - start, usable);
    }
    if (usable <= 0)
    {
        err = "El archivo no contiene audio válido: " + file.getFileName().toStdString();
        return LP_ERR_INVALID_ARGUMENT;
    }

    const bool resample = std::abs (reader->sampleRate - sampleRate) >= 0.5;
    const auto frames = resample ? (juce::int64) std::ceil ((double) usable * sampleRate / reader->sampleRate) : usable;
    auto left = std::make_unique<float[]> ((size_t) frames);
    auto right = std::make_unique<float[]> ((size_t) frames);
    float* dst[2] = { left.get(), right.get() };
    for (int c = 0; c < 2; ++c)
    {
        const float* src = decoded.getReadPointer (juce::jmin (c, channels - 1), (int) start);
        if (resample)
        {
            r8b::CDSPResampler24 resampler (reader->sampleRate, sampleRate, 1 << 16);
            resampler.oneshot (src, (int) usable, dst[c], (int) frames);
        }
        else
            std::memcpy (dst[c], src, (size_t) frames * sizeof (float));
    }
    out->left = left.release();
    out->right = right.release();
    out->frames = frames;
    out->sample_rate = sampleRate;
    return LP_OK;
}
} // namespace

extern "C" lp_result lp_decode_file (const char* path_utf8, double sample_rate, lp_audio* out, char* error, size_t error_capacity)
{
    if (path_utf8 == nullptr || out == nullptr || ! std::isfinite (sample_rate) || sample_rate < 8000.0 || sample_rate > 384000.0)
        return LP_ERR_INVALID_ARGUMENT;
    *out = {};
    std::string err;
    try
    {
        const auto r = decode (path_utf8, sample_rate, out, err);
        if (r != LP_OK)
            writeError (err, error, error_capacity);
        return r;
    }
    catch (const std::bad_alloc&)
    {
        writeError ("No hay memoria suficiente para abrir la canción", error, error_capacity);
    }
    catch (const std::exception& e)
    {
        writeError (e.what(), error, error_capacity);
    }
    catch (...)
    {
        writeError ("error interno al decodificar", error, error_capacity);
    }
    lp_audio_free (out);
    return LP_ERR_INTERNAL;
}

extern "C" void lp_audio_free (lp_audio* audio)
{
    if (audio == nullptr)
        return;
    delete[] audio->left;
    delete[] audio->right;
    *audio = {};
}

extern "C" lp_result lp_analyze_tempo (const float* mono, int64_t frames, double sample_rate, int32_t beats_per_bar, char* buffer,
                                       size_t capacity, size_t* out_required)
{
    if (mono == nullptr || frames <= 0 || out_required == nullptr || (buffer == nullptr && capacity != 0)
        || ! std::isfinite (sample_rate) || sample_rate < 8000.0 || beats_per_bar < 1 || beats_per_bar > 16
        || frames > (int64_t) (sample_rate * maxDecodeSeconds))
        return LP_ERR_INVALID_ARGUMENT;
    try
    {
        using namespace liveplayer::analysis;
        const std::vector<float> signal (mono, mono + frames);
        const auto tempo = detectTempo (inputFromMono (signal, sample_rate), beats_per_bar);
        auto* obj = new juce::DynamicObject();
        obj->setProperty ("valid", tempo.valid);
        obj->setProperty ("bpm", tempo.bpm);
        obj->setProperty ("confidence", tempo.confidence);
        obj->setProperty ("beatOffsetSec", tempo.beatOffsetSec);
        obj->setProperty ("downbeatOffsetSec", tempo.downbeatOffsetSec);
        const auto json = juce::JSON::toString (juce::var (obj), true).toStdString();
        *out_required = json.size() + 1;
        if (buffer == nullptr)
            return LP_OK;
        if (capacity < json.size() + 1)
            return LP_ERR_BUFFER_TOO_SMALL;
        std::memcpy (buffer, json.c_str(), json.size() + 1);
        return LP_OK;
    }
    catch (...)
    {
        return LP_ERR_INTERNAL;
    }
}
