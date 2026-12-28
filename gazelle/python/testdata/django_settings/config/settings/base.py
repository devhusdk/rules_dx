THIRD_PARTY_APPS = ["crispy_forms"]
LOCAL_APPS = ("accounts.apps.AccountsConfig", "pages")

INSTALLED_APPS = ["django.contrib.admin", *THIRD_PARTY_APPS]
INSTALLED_APPS += LOCAL_APPS
MIDDLEWARE = ["whitenoise.middleware.WhiteNoiseMiddleware"]
ROOT_URLCONF = "config.urls"
