using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Media.Animation;
using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Windows.Foundation;
using System.Runtime.InteropServices.WindowsRuntime;
using SixLabors.ImageSharp;
using SixLabors.ImageSharp.PixelFormats;
using SixLabors.ImageSharp.Processing;
using XamlImage = Microsoft.UI.Xaml.Controls.Image;
using SharpImage = SixLabors.ImageSharp.Image;

namespace FlairX_Mod_Manager.Controls
{
    public sealed partial class ImageCropInspectionPanel
    {
        private Image<Rgba32>? _sourceImage;
        private SixLabors.ImageSharp.Rectangle _cropRect;
        private SixLabors.ImageSharp.Rectangle _initialCropRect;
        private double _aspectRatio;
        private bool _maintainAspectRatio;
        private string? _dragHandle;
        private Windows.Foundation.Point _dragStartPoint;
        private SixLabors.ImageSharp.Rectangle _dragStartRect;
        private bool _isDragging;
        private TaskCompletionSource<CropResult>? _completionSource;
        private const int MinCropSize = 50;

        private bool _choosingDifferentFile = false;

        /// <summary>
        /// Single image mode - original behavior
        /// </summary>
        public Task<CropResult> ShowForImageAsync(Image<Rgba32> sourceImage, SixLabors.ImageSharp.Rectangle initialCropRect, double targetAspectRatio, bool maintainAspectRatio, string imageType, bool isProtected = false)
        {
            _isBatchMode = false;
            _sourceImage = sourceImage;
            _cropRect = initialCropRect;
            _initialCropRect = initialCropRect;
            _aspectRatio = targetAspectRatio;
            _maintainAspectRatio = maintainAspectRatio;
            _completionSource = new TaskCompletionSource<CropResult>();

            // Load translations
            var lang = SharedUtilities.LoadLanguageDictionary();
            
            // Update title based on image type
            TitleText.Text = $"{SharedUtilities.GetTranslation(lang, "CropPanel_Title") ?? "Adjust Crop Area"} - {imageType}";
            
            // Show aspect ratio info only for specific image types (minitile, catprev, catmini)
            bool showAspectRatio = imageType.StartsWith("minitile", StringComparison.OrdinalIgnoreCase) ||
                                   imageType.StartsWith("catprev", StringComparison.OrdinalIgnoreCase) ||
                                   imageType.StartsWith("catmini", StringComparison.OrdinalIgnoreCase);
            
            if (showAspectRatio && maintainAspectRatio)
            {
                SubtitleText.Text = $"{SharedUtilities.GetTranslation(lang, "CropPanel_AspectLocked") ?? "Aspect ratio locked to"} {targetAspectRatio:F2}:1";
            }
            else if (maintainAspectRatio)
            {
                SubtitleText.Text = "Drag to reposition, use handles to resize";
            }
            else
            {
                SubtitleText.Text = SharedUtilities.GetTranslation(lang, "CropPanel_FreeAspect") ?? "Free aspect ratio - drag handles to resize";
            }
            
            // Update button texts
            StopButtonText.Text = SharedUtilities.GetTranslation(lang, "Stop") ?? "Stop";
            ResetButtonText.Text = SharedUtilities.GetTranslation(lang, "CropPanel_Reset") ?? "Crop Reset";
            DeleteButtonText.Text = SharedUtilities.GetTranslation(lang, "CropPanel_Delete") ?? "Delete";
            SkipButtonText.Text = SharedUtilities.GetTranslation(lang, "CropPanel_Skip") ?? "Skip";
            ConfirmButton.Content = SharedUtilities.GetTranslation(lang, "Confirm") ?? "Confirm";
            ChooseDifferentFileButtonText.Text = SharedUtilities.GetTranslation(lang, "CropPanel_ChooseDifferentFile") ?? "Choose different file";
            HintText.Text = _maintainAspectRatio
                ? SharedUtilities.GetTranslation(lang, "CropPanel_HintLocked") ?? "Drag to move • All handles keep the locked aspect ratio"
                : SharedUtilities.GetTranslation(lang, "CropPanel_Hint") ?? "Drag to move • Handles resize the crop area";
            
            // For category images (catprev, catmini), hide Skip and Delete buttons
            // Crop is required for categories, and Delete = Stop (cleanup happens anyway)
            bool isCategoryImage = imageType.StartsWith("catprev", StringComparison.OrdinalIgnoreCase) || 
                                   imageType.StartsWith("catmini", StringComparison.OrdinalIgnoreCase);
            
            // For minitile, hide Delete but keep Skip (user can skip minitile generation)
            bool isMinitile = imageType.StartsWith("minitile", StringComparison.OrdinalIgnoreCase);
            
            SkipButton.Visibility = isCategoryImage ? Visibility.Collapsed : Visibility.Visible;
            DeleteButton.Visibility = (isCategoryImage || isMinitile) ? Visibility.Collapsed : Visibility.Visible;
            
            // Hide Stop button for minitile (use Skip instead)
            StopButton.Visibility = isMinitile ? Visibility.Collapsed : Visibility.Visible;
            
            // Show "Choose different file" only for minitile and catprev/catmini
            ChooseDifferentFileButton.Visibility = (isMinitile || isCategoryImage) ? Visibility.Visible : Visibility.Collapsed;
            
            // Disable Delete button if this file is protected (only relevant when visible)
            DeleteButton.IsEnabled = !isProtected;
            
            // Hide batch mode UI
            BatchListPanel.Visibility = Visibility.Collapsed;
            BatchListColumn.Width = new GridLength(0);
            BatchCounterText.Visibility = Visibility.Collapsed;
            NextButton.Visibility = Visibility.Collapsed;
            FinalizeButton.Visibility = Visibility.Collapsed;
            ConfirmButton.Visibility = Visibility.Visible;

            // Load image
            LoadImage();
            UpdateInfoText();
            
            // Update overlay after layout is ready
            _isInitialized = false;
            this.LayoutUpdated += OnLayoutUpdated;

            return _completionSource.Task;
        }

        private async void LoadImage()
        {
            try
            {
                if (_sourceImage == null)
                {
                    return;
                }

                // Capture the current image: it may be replaced while the encode runs.
                var source = _sourceImage;
                var expectedWidth = source.Width;
                var expectedHeight = source.Height;

                try
                {
                    // PNG-encoding a full-resolution image is expensive and used to run on the UI
                    // thread, freezing the panel every time it opened or switched image. Encode
                    // off-thread, then create the BitmapImage back on the UI thread.
                    var png = await System.Threading.Tasks.Task.Run(() =>
                    {
                        using var buffer = new System.IO.MemoryStream();
                        // The crop panel never displays more than a few hundred pixels.
                        // Encoding a full 4K image as PNG here froze the panel and wasted
                        // hundreds of MB; use a downscaled preview, while keeping the
                        // crop rectangle in original image coordinates.
                        const int maxPreviewDimension = 1600;
                        double displayScale = Math.Min(
                            1.0,
                            maxPreviewDimension / (double)Math.Max(source.Width, source.Height));
                        if (displayScale < 1.0)
                        {
                            using var preview = source.Clone(ctx => ctx.Resize(new ResizeOptions
                            {
                                Size = new SixLabors.ImageSharp.Size(
                                    Math.Max(1, (int)Math.Round(source.Width * displayScale)),
                                    Math.Max(1, (int)Math.Round(source.Height * displayScale))),
                                Mode = ResizeMode.Stretch,
                                Sampler = KnownResamplers.Bicubic
                            }));
                            preview.SaveAsPng(buffer);
                        }
                        else
                        {
                            source.SaveAsPng(buffer);
                        }
                        return buffer.ToArray();
                    });

                    if (!ReferenceEquals(_sourceImage, source))
                    {
                        // A newer image was loaded while we were encoding - drop this result.
                        return;
                    }

                    using var ms = new System.IO.MemoryStream(png);
                    var bitmapImage = new BitmapImage();
                    bitmapImage.SetSource(ms.AsRandomAccessStream());
                    SourceImage.Source = bitmapImage;
                    SourceImage.Stretch = Stretch.Fill;
                    SourceImage.Width = expectedWidth;
                    SourceImage.Height = expectedHeight;

                    // Set canvas size to image size
                    ImageCanvas.Width = expectedWidth;
                    ImageCanvas.Height = expectedHeight;
                }
                catch (Exception ex)
                {
                    Logger.LogError("[CROP_PANEL] LoadImage: Failed to load image for crop inspection", ex);
                }
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("ImageCropInspectionPanel.LoadImage failed: canceled");
            }
            catch (System.Exception ex)
            {
                Logger.LogError("ImageCropInspectionPanel.LoadImage failed", ex);
            }
        }

        private void UpdateCropOverlay()
        {
            if (_sourceImage == null) return;
            
            // Check if layout is ready
            if (ImageCanvas.ActualWidth <= 0 || ImageCanvas.ActualHeight <= 0 ||
                CropOverlayCanvas.ActualWidth <= 0 || CropOverlayCanvas.ActualHeight <= 0)
            {
                return; // Layout not ready yet
            }

            try
            {
                // Update dimmed areas in image space
                DimTop.Width = _sourceImage.Width;
                DimTop.Height = Math.Max(0, _cropRect.Y);
                Canvas.SetLeft(DimTop, 0);
                Canvas.SetTop(DimTop, 0);

                DimLeft.Width = Math.Max(0, _cropRect.X);
                DimLeft.Height = _cropRect.Height;
                Canvas.SetLeft(DimLeft, 0);
                Canvas.SetTop(DimLeft, _cropRect.Y);

                DimRight.Width = Math.Max(0, _sourceImage.Width - (_cropRect.X + _cropRect.Width));
                DimRight.Height = _cropRect.Height;
                Canvas.SetLeft(DimRight, _cropRect.X + _cropRect.Width);
                Canvas.SetTop(DimRight, _cropRect.Y);

                DimBottom.Width = _sourceImage.Width;
                DimBottom.Height = Math.Max(0, _sourceImage.Height - (_cropRect.Y + _cropRect.Height));
                Canvas.SetLeft(DimBottom, 0);
                Canvas.SetTop(DimBottom, _cropRect.Y + _cropRect.Height);

                // Convert crop rect from image space to screen space
                var topLeft = ImageCanvas.TransformToVisual(CropOverlayCanvas).TransformPoint(new Windows.Foundation.Point(_cropRect.X, _cropRect.Y));
                var bottomRight = ImageCanvas.TransformToVisual(CropOverlayCanvas).TransformPoint(new Windows.Foundation.Point(_cropRect.X + _cropRect.Width, _cropRect.Y + _cropRect.Height));
                
                // Validate transform results
                if (double.IsNaN(topLeft.X) || double.IsNaN(topLeft.Y) || 
                    double.IsNaN(bottomRight.X) || double.IsNaN(bottomRight.Y))
                {
                    Logger.LogWarning("Invalid transform results in UpdateCropOverlay");
                    return;
                }
                
                double screenX = topLeft.X;
                double screenY = topLeft.Y;
                double screenWidth = bottomRight.X - topLeft.X;
                double screenHeight = bottomRight.Y - topLeft.Y;

                // Update crop rectangle in screen space
                Canvas.SetLeft(CropRectangle, screenX);
                Canvas.SetTop(CropRectangle, screenY);
                CropRectangle.Width = screenWidth;
                CropRectangle.Height = screenHeight;

                // Update corner handles in screen space
                Canvas.SetLeft(HandleTopLeft, screenX - 10);
                Canvas.SetTop(HandleTopLeft, screenY - 10);

                Canvas.SetLeft(HandleTopRight, screenX + screenWidth - 10);
                Canvas.SetTop(HandleTopRight, screenY - 10);

                Canvas.SetLeft(HandleBottomLeft, screenX - 10);
                Canvas.SetTop(HandleBottomLeft, screenY + screenHeight - 10);

                Canvas.SetLeft(HandleBottomRight, screenX + screenWidth - 10);
                Canvas.SetTop(HandleBottomRight, screenY + screenHeight - 10);

                // Update edge handles in screen space
                Canvas.SetLeft(HandleTop, screenX + screenWidth / 2 - 25);
                Canvas.SetTop(HandleTop, screenY - 5);

                Canvas.SetLeft(HandleBottom, screenX + screenWidth / 2 - 25);
                Canvas.SetTop(HandleBottom, screenY + screenHeight - 5);

                Canvas.SetLeft(HandleLeft, screenX - 5);
                Canvas.SetTop(HandleLeft, screenY + screenHeight / 2 - 25);

                Canvas.SetLeft(HandleRight, screenX + screenWidth - 5);
                Canvas.SetTop(HandleRight, screenY + screenHeight / 2 - 25);
            }
            catch (Exception ex)
            {
                Logger.LogError("Error updating crop overlay", ex);
            }
        }

        private void UpdateInfoText()
        {
            if (_sourceImage == null) return;

            CropInfoText.Text = $"Crop: {_cropRect.Width} × {_cropRect.Height}";
            ImageInfoText.Text = $"Image: {_sourceImage.Width} × {_sourceImage.Height}";
        }

        private void Handle_PointerPressed(object sender, PointerRoutedEventArgs e)
        {
            if (sender is FrameworkElement element && element.Tag is string handle)
            {
                _dragHandle = handle;
                var screenPoint = e.GetCurrentPoint(ImageContainer).Position;
                _dragStartPoint = ImageContainer.TransformToVisual(ImageCanvas).TransformPoint(screenPoint);
                _dragStartRect = _cropRect;
                _isDragging = true;
                element.CapturePointer(e.Pointer);
                e.Handled = true;
            }
        }

        private void CropBody_PointerPressed(object sender, PointerRoutedEventArgs e)
        {
            _dragHandle = "Body";
            var screenPoint = e.GetCurrentPoint(ImageContainer).Position;
            _dragStartPoint = ImageContainer.TransformToVisual(ImageCanvas).TransformPoint(screenPoint);
            _dragStartRect = _cropRect;
            _isDragging = true;
            CropRectangle.CapturePointer(e.Pointer);
            e.Handled = true;
        }

        private void Canvas_PointerPressed(object sender, PointerRoutedEventArgs e)
        {
            // Clicking on canvas (not on handles) does nothing
        }

        private void Canvas_PointerMoved(object sender, PointerRoutedEventArgs e)
        {
            if (!_isDragging || _sourceImage == null || string.IsNullOrEmpty(_dragHandle)) return;

            try
            {
                // Get pointer position in image space
                var currentPoint = e.GetCurrentPoint(ImageContainer).Position;
                var imagePoint = ImageContainer.TransformToVisual(ImageCanvas).TransformPoint(currentPoint);
                var deltaX = imagePoint.X - _dragStartPoint.X;
                var deltaY = imagePoint.Y - _dragStartPoint.Y;

                var newRect = _dragHandle switch
                {
                    "Body" => MoveCrop(_dragStartRect, deltaX, deltaY),
                    "TopLeft" => ResizeCorner(_dragStartRect, deltaX, deltaY, left: true, top: true),
                    "TopRight" => ResizeCorner(_dragStartRect, deltaX, deltaY, left: false, top: true),
                    "BottomLeft" => ResizeCorner(_dragStartRect, deltaX, deltaY, left: true, top: false),
                    "BottomRight" => ResizeCorner(_dragStartRect, deltaX, deltaY, left: false, top: false),
                    "Top" => ResizeTopBottom(_dragStartRect, deltaY, top: true),
                    "Bottom" => ResizeTopBottom(_dragStartRect, deltaY, top: false),
                    "Left" => ResizeLeftRight(_dragStartRect, deltaX, left: true),
                    "Right" => ResizeLeftRight(_dragStartRect, deltaX, left: false),
                    _ => _dragStartRect
                };

                _cropRect = newRect;
                UpdateCropOverlay();
                UpdateInfoText();
            }
            catch (Exception ex)
            {
                Logger.LogError("Error during crop adjustment", ex);
            }
        }

        private SixLabors.ImageSharp.Rectangle MoveCrop(
            SixLabors.ImageSharp.Rectangle start,
            double deltaX,
            double deltaY)
        {
            if (_sourceImage == null) return start;

            int x = (int)Math.Round(start.X + deltaX);
            int y = (int)Math.Round(start.Y + deltaY);
            x = Math.Clamp(x, 0, Math.Max(0, _sourceImage.Width - start.Width));
            y = Math.Clamp(y, 0, Math.Max(0, _sourceImage.Height - start.Height));
            return new SixLabors.ImageSharp.Rectangle(x, y, start.Width, start.Height);
        }

        private SixLabors.ImageSharp.Rectangle ResizeCorner(
            SixLabors.ImageSharp.Rectangle start,
            double deltaX,
            double deltaY,
            bool left,
            bool top)
        {
            if (_sourceImage == null) return start;

            // Opposite corner stays fixed. That makes resizing predictable even when
            // the pointer leaves the image or crosses the opposite edge.
            double anchorX = left ? start.X + start.Width : start.X;
            double anchorY = top ? start.Y + start.Height : start.Y;
            double maxWidth = left ? anchorX : _sourceImage.Width - anchorX;
            double maxHeight = top ? anchorY : _sourceImage.Height - anchorY;
            double rawWidth = start.Width + (left ? -deltaX : deltaX);
            double rawHeight = start.Height + (top ? -deltaY : deltaY);
            int minWidth = Math.Min(MinCropSize, _sourceImage.Width);
            int minHeight = Math.Min(MinCropSize, _sourceImage.Height);

            if (_maintainAspectRatio)
            {
                double ratio = _aspectRatio > 0 ? _aspectRatio : 1;
                double baseWidth = Math.Max(1, start.Width);
                double baseHeight = baseWidth / ratio;
                double desiredScale =
                    Math.Abs(rawWidth / baseWidth - 1) >= Math.Abs(rawHeight / baseHeight - 1)
                        ? rawWidth / baseWidth
                        : rawHeight / baseHeight;

                double maxScale = Math.Min(maxWidth / baseWidth, maxHeight / baseHeight);
                double minScale = Math.Max(minWidth / baseWidth, minHeight / baseHeight);
                if (maxScale < minScale) maxScale = minScale;
                double scale = Math.Clamp(desiredScale, minScale, maxScale);

                int width = Math.Max(1, (int)Math.Round(baseWidth * scale));
                int height = Math.Max(1, (int)Math.Round(width / ratio));
                ClampAspectSize(ref width, ref height, maxWidth, maxHeight, ratio);

                int x = left ? (int)Math.Round(anchorX - width) : (int)Math.Round(anchorX);
                int y = top ? (int)Math.Round(anchorY - height) : (int)Math.Round(anchorY);
                return ClampRect(new SixLabors.ImageSharp.Rectangle(x, y, width, height));
            }

            int freeWidth = (int)Math.Round(Math.Clamp(rawWidth, minWidth, Math.Max(minWidth, maxWidth)));
            int freeHeight = (int)Math.Round(Math.Clamp(rawHeight, minHeight, Math.Max(minHeight, maxHeight)));
            int freeX = left ? (int)Math.Round(anchorX - freeWidth) : (int)Math.Round(anchorX);
            int freeY = top ? (int)Math.Round(anchorY - freeHeight) : (int)Math.Round(anchorY);
            return ClampRect(new SixLabors.ImageSharp.Rectangle(freeX, freeY, freeWidth, freeHeight));
        }

        private SixLabors.ImageSharp.Rectangle ResizeTopBottom(
            SixLabors.ImageSharp.Rectangle start,
            double deltaY,
            bool top)
        {
            if (_sourceImage == null) return start;

            double anchorY = top ? start.Y + start.Height : start.Y;
            double maxHeight = top ? anchorY : _sourceImage.Height - anchorY;
            double rawHeight = start.Height + (top ? -deltaY : deltaY);
            double centerX = start.X + start.Width / 2.0;
            int minWidth = Math.Min(MinCropSize, _sourceImage.Width);
            int minHeight = Math.Min(MinCropSize, _sourceImage.Height);

            if (_maintainAspectRatio)
            {
                double ratio = _aspectRatio > 0 ? _aspectRatio : 1;
                double baseWidth = Math.Max(1, start.Width);
                double baseHeight = baseWidth / ratio;
                double maxWidth = 2 * Math.Min(centerX, _sourceImage.Width - centerX);
                double desiredScale = rawHeight / baseHeight;
                double maxScale = Math.Min(maxWidth / baseWidth, maxHeight / baseHeight);
                double minScale = Math.Max(minWidth / baseWidth, minHeight / baseHeight);
                if (maxScale < minScale) maxScale = minScale;
                double scale = Math.Clamp(desiredScale, minScale, maxScale);

                int width = Math.Max(1, (int)Math.Round(baseWidth * scale));
                int height = Math.Max(1, (int)Math.Round(width / ratio));
                ClampAspectSize(ref width, ref height, maxWidth, maxHeight, ratio);

                int x = (int)Math.Round(centerX - width / 2.0);
                int y = top ? (int)Math.Round(anchorY - height) : (int)Math.Round(anchorY);
                return ClampRect(new SixLabors.ImageSharp.Rectangle(x, y, width, height));
            }

            int freeHeight = (int)Math.Round(Math.Clamp(rawHeight, minHeight, Math.Max(minHeight, maxHeight)));
            int freeY = top ? (int)Math.Round(anchorY - freeHeight) : (int)Math.Round(anchorY);
            return ClampRect(new SixLabors.ImageSharp.Rectangle(start.X, freeY, start.Width, freeHeight));
        }

        private SixLabors.ImageSharp.Rectangle ResizeLeftRight(
            SixLabors.ImageSharp.Rectangle start,
            double deltaX,
            bool left)
        {
            if (_sourceImage == null) return start;

            double anchorX = left ? start.X + start.Width : start.X;
            double maxWidth = left ? anchorX : _sourceImage.Width - anchorX;
            double rawWidth = start.Width + (left ? -deltaX : deltaX);
            double centerY = start.Y + start.Height / 2.0;
            int minWidth = Math.Min(MinCropSize, _sourceImage.Width);
            int minHeight = Math.Min(MinCropSize, _sourceImage.Height);

            if (_maintainAspectRatio)
            {
                double ratio = _aspectRatio > 0 ? _aspectRatio : 1;
                double baseWidth = Math.Max(1, start.Width);
                double baseHeight = baseWidth / ratio;
                double maxHeight = 2 * Math.Min(centerY, _sourceImage.Height - centerY);
                double desiredScale = rawWidth / baseWidth;
                double maxScale = Math.Min(maxWidth / baseWidth, maxHeight / baseHeight);
                double minScale = Math.Max(minWidth / baseWidth, minHeight / baseHeight);
                if (maxScale < minScale) maxScale = minScale;
                double scale = Math.Clamp(desiredScale, minScale, maxScale);

                int width = Math.Max(1, (int)Math.Round(baseWidth * scale));
                int height = Math.Max(1, (int)Math.Round(width / ratio));
                ClampAspectSize(ref width, ref height, maxWidth, maxHeight, ratio);

                int x = left ? (int)Math.Round(anchorX - width) : (int)Math.Round(anchorX);
                int y = (int)Math.Round(centerY - height / 2.0);
                return ClampRect(new SixLabors.ImageSharp.Rectangle(x, y, width, height));
            }

            int freeWidth = (int)Math.Round(Math.Clamp(rawWidth, minWidth, Math.Max(minWidth, maxWidth)));
            int freeX = left ? (int)Math.Round(anchorX - freeWidth) : (int)Math.Round(anchorX);
            return ClampRect(new SixLabors.ImageSharp.Rectangle(freeX, start.Y, freeWidth, start.Height));
        }

        private static void ClampAspectSize(
            ref int width,
            ref int height,
            double maxWidth,
            double maxHeight,
            double ratio)
        {
            int maxW = Math.Max(1, (int)Math.Floor(maxWidth));
            int maxH = Math.Max(1, (int)Math.Floor(maxHeight));
            if (width > maxW)
            {
                width = maxW;
                height = Math.Max(1, (int)Math.Round(width / ratio));
            }
            if (height > maxH)
            {
                height = maxH;
                width = Math.Max(1, (int)Math.Round(height * ratio));
            }
            if (width > maxW) width = maxW;
            if (height > maxH) height = maxH;
        }

        private SixLabors.ImageSharp.Rectangle ClampRect(SixLabors.ImageSharp.Rectangle rect)
        {
            if (_sourceImage == null) return rect;

            rect.Width = Math.Clamp(rect.Width, 1, _sourceImage.Width);
            rect.Height = Math.Clamp(rect.Height, 1, _sourceImage.Height);
            rect.X = Math.Clamp(rect.X, 0, Math.Max(0, _sourceImage.Width - rect.Width));
            rect.Y = Math.Clamp(rect.Y, 0, Math.Max(0, _sourceImage.Height - rect.Height));
            return rect;
        }

        private void Canvas_PointerReleased(object sender, PointerRoutedEventArgs e)
        {
            if (_isDragging)
            {
                _isDragging = false;
                _dragHandle = null;
            }
        }

        private void Canvas_PointerExited(object sender, PointerRoutedEventArgs e)
        {
            // Don't stop dragging when pointer exits - user might drag outside
        }

        private void AdjustForAspectRatio(ref SixLabors.ImageSharp.Rectangle rect, string corner)
        {
            // Use CURRENT crop aspect ratio (not initial _aspectRatio)
            // This allows user to change aspect with edge handles, then maintain it with corners
            double targetAspect = (double)_dragStartRect.Width / _dragStartRect.Height;
            double currentAspect = (double)rect.Width / rect.Height;
            
            if (Math.Abs(currentAspect - targetAspect) > 0.01)
            {
                // Adjust based on which dimension changed more
                int newWidth = (int)(rect.Height * targetAspect);
                int newHeight = (int)(rect.Width / targetAspect);
                
                // Choose adjustment that keeps crop area larger
                if (newWidth >= rect.Width)
                {
                    rect.Width = newWidth;
                }
                else
                {
                    rect.Height = newHeight;
                }

                // Adjust position for top/left corners
                if (corner == "TopLeft")
                {
                    rect.X = _dragStartRect.X + _dragStartRect.Width - rect.Width;
                    rect.Y = _dragStartRect.Y + _dragStartRect.Height - rect.Height;
                }
                else if (corner == "TopRight")
                {
                    rect.Y = _dragStartRect.Y + _dragStartRect.Height - rect.Height;
                }
                else if (corner == "BottomLeft")
                {
                    rect.X = _dragStartRect.X + _dragStartRect.Width - rect.Width;
                }
            }
        }

        private SixLabors.ImageSharp.Rectangle ConstrainToImageBounds(SixLabors.ImageSharp.Rectangle rect)
        {
            if (_sourceImage == null) return rect;

            // Only constrain position when moving, not when resizing
            // This prevents size changes when dragging to edges
            
            // Ensure rect doesn't go outside image bounds
            // First constrain size if needed (only if it's bigger than image)
            if (rect.Width > _sourceImage.Width)
                rect.Width = _sourceImage.Width;
            if (rect.Height > _sourceImage.Height)
                rect.Height = _sourceImage.Height;

            // Then constrain position (clamp to valid range)
            if (rect.X < 0)
            {
                // Only move position, don't change size
                rect.X = 0;
            }
            if (rect.Y < 0)
            {
                rect.Y = 0;
            }
            if (rect.X + rect.Width > _sourceImage.Width)
            {
                // Move left to fit, don't shrink
                rect.X = Math.Max(0, _sourceImage.Width - rect.Width);
            }
            if (rect.Y + rect.Height > _sourceImage.Height)
            {
                // Move up to fit, don't shrink
                rect.Y = Math.Max(0, _sourceImage.Height - rect.Height);
            }

            return rect;
        }

        private void ConfirmButton_Click(object sender, RoutedEventArgs e)
        {
            _completionSource?.SetResult(new CropResult { Action = CropAction.Confirm, CropRectangle = _cropRect });
            CloseRequested?.Invoke(this, EventArgs.Empty);
        }

        private void StopButton_Click(object sender, RoutedEventArgs e)
        {
            // Stop entire optimization process
            if (_isBatchMode)
            {
                // Return null to indicate cancellation
                _batchCompletionSource?.SetResult(null);
            }
            else
            {
                _completionSource?.SetResult(new CropResult { Action = CropAction.Cancel, CropRectangle = _cropRect });
            }
            CloseRequested?.Invoke(this, EventArgs.Empty);
        }

        private async void ChooseDifferentFileButton_Click(object sender, RoutedEventArgs e)
        {
            try
            {
                _choosingDifferentFile = true;
                CloseRequested?.Invoke(this, EventArgs.Empty);
                await Task.Delay(300);
                _completionSource?.SetResult(new CropResult { Action = CropAction.ChooseDifferentFile, CropRectangle = _cropRect });
            }
            catch (System.OperationCanceledException)
            {
                Logger.LogDebug("ImageCropInspectionPanel.ChooseDifferentFileButton_Click failed: canceled");
            }
            catch (System.Exception ex)
            {
                Logger.LogError("ImageCropInspectionPanel.ChooseDifferentFileButton_Click failed", ex);
            }
        }
    }
}
